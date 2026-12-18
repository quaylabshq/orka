package server

import (
	"context"
	"encoding/base64"
	"encoding/json"
	"io"
	"net/http"
	"strings"
	"sync"
	"time"

	"github.com/jackc/pgx/v5"
)

// One session-bound listener per active server, outside the request pool.
// A broken listener ends its streams. Reconnecting clients refresh their
// cursors after ready, covering changes committed during the interruption.
type liveBroker struct {
	mu       sync.Mutex
	conn     *pgx.Conn
	cancel   context.CancelFunc
	projects map[string]*liveAudience
	stopped  bool
}

type liveAudience struct {
	watchers map[chan bool]string // true requires rechecking project membership
	timers   map[string]*time.Timer
}

type liveEvent struct {
	Project, Room                 string
	Quiet, Access, Ended, Removed bool
	Age                           int64 // milliseconds since the last lease (or explicit end) on the database clock
}

func (b *liveBroker) subscribe(ctx context.Context, store *Store, project, user string) (chan bool, error) {
	b.mu.Lock()
	defer b.mu.Unlock()
	if b.stopped {
		return nil, &HTTPError{Status: 503, Message: "Live server stopping"}
	}
	if b.conn == nil {
		start, cancel := context.WithTimeout(ctx, 8*time.Second)
		defer cancel()
		conn, err := pgx.ConnectConfig(start, store.Pool.Config().ConnConfig)
		if err != nil {
			return nil, err
		}
		if _, err = conn.Exec(start, "listen orka_live"); err != nil {
			_ = conn.Close(start)
			return nil, err
		}
		run, stop := context.WithCancel(context.Background())
		b.conn, b.cancel = conn, stop
		b.projects = make(map[string]*liveAudience)
		go b.listen(run, conn)
	}
	audience := b.projects[project]
	if audience == nil {
		audience = &liveAudience{watchers: make(map[chan bool]string), timers: make(map[string]*time.Timer)}
		b.projects[project] = audience
	}
	n := 0
	for _, id := range audience.watchers {
		if id == user {
			n++
		}
	}
	if n >= 16 {
		return nil, &HTTPError{Status: 429, Message: "Too many live streams"}
	}
	wake := make(chan bool, 1)
	audience.watchers[wake] = user
	return wake, nil
}

func (b *liveBroker) unsubscribe(project string, wake chan bool) {
	b.mu.Lock()
	defer b.mu.Unlock()
	audience := b.projects[project]
	if audience == nil {
		return
	}
	delete(audience.watchers, wake)
	if len(audience.watchers) == 0 {
		for _, timer := range audience.timers {
			timer.Stop()
		}
		delete(b.projects, project)
		if len(b.projects) == 0 {
			b.disconnect()
		}
	}
}

func (b *liveBroker) shutdown() {
	b.mu.Lock()
	defer b.mu.Unlock()
	b.stopped = true
	b.disconnect()
}

func (b *liveBroker) disconnect() {
	if b.conn == nil {
		return
	}
	b.cancel()
	b.conn = nil
	for _, audience := range b.projects {
		for wake := range audience.watchers {
			close(wake)
		}
		for _, timer := range audience.timers {
			timer.Stop()
		}
	}
	b.projects = nil
}

func (b *liveBroker) listen(ctx context.Context, conn *pgx.Conn) {
	defer conn.Close(context.Background())
	for {
		notification, err := conn.WaitForNotification(ctx)
		var event liveEvent
		b.mu.Lock()
		if b.conn != conn {
			b.mu.Unlock()
			return
		}
		if err != nil || json.Unmarshal([]byte(notification.Payload), &event) != nil {
			b.disconnect()
			b.mu.Unlock()
			return
		}
		if audience := b.projects[event.Project]; audience != nil {
			if event.Room != "" {
				b.schedule(audience, event)
			}
			if !event.Quiet {
				audience.signal(event.Access)
			}
		}
		b.mu.Unlock()
	}
}

// Coalesce committed changes, keeping any pending access check. A slow
// connection must never hold up delivery to other project members.
func (audience *liveAudience) signal(access bool) {
	for wake := range audience.watchers {
		check := access
		select {
		case pending := <-wake:
			check = check || pending
		default:
		}
		wake <- check
	}
}

// Install one deadline at a time. Healthy renewals silently move it forward.
// No host message is needed to wake viewers at offline, end or directory expiry.
func (b *liveBroker) schedule(audience *liveAudience, event liveEvent) {
	if previous := audience.timers[event.Room]; previous != nil {
		previous.Stop()
		delete(audience.timers, event.Room)
	}
	if event.Removed {
		return
	}
	deadlines := []time.Duration{10 * time.Second, time.Minute, time.Minute + 4*time.Hour}
	if event.Ended {
		deadlines = []time.Duration{4 * time.Hour}
	}
	for _, deadline := range deadlines {
		delay := deadline - time.Duration(event.Age)*time.Millisecond
		if delay <= 0 {
			continue
		}
		var timer *time.Timer
		timer = time.AfterFunc(delay, func() {
			b.mu.Lock()
			defer b.mu.Unlock()
			if b.projects[event.Project] != audience || audience.timers[event.Room] != timer {
				return
			}
			audience.signal(false)
			event.Age = deadline.Milliseconds()
			b.schedule(audience, event)
		})
		audience.timers[event.Room] = timer
		break
	}
}

func (b *liveBroker) seed(project string, wake chan bool, rows []Object) {
	b.mu.Lock()
	defer b.mu.Unlock()
	audience := b.projects[project]
	if audience == nil || audience.watchers[wake] == "" {
		return
	}
	for _, row := range rows {
		room := text(row["room_id"])
		if audience.timers[room] == nil {
			b.schedule(audience, liveEvent{Project: project, Room: room, Age: number(row["age"]), Ended: flag(row["ended"])})
		}
	}
}

// Authentication has already succeeded. The token's expiration may only
// shorten a stream, never extend its lifetime or authorize any operation.
func liveStreamLifetime(auth string) time.Duration {
	const limit = time.Hour
	parts := strings.Split(strings.TrimPrefix(auth, "Bearer "), ".")
	if len(parts) == 3 {
		payload, err := base64.RawURLEncoding.DecodeString(parts[1])
		var claim struct{ Exp int64 }
		if err == nil && json.Unmarshal(payload, &claim) == nil && claim.Exp > 0 {
			return min(limit, time.Until(time.Unix(claim.Exp, 0)))
		}
	}
	return limit
}

func (a *API) streamLive(w http.ResponseWriter, req *http.Request, user, project string) error {
	ctx := req.Context()
	member := func() error {
		_, err := a.Store.read(ctx, func(q *Queries) any {
			q.Require(a.Store.liveMember(q, user), 404, "Not found")
			a.Store.member(q, user, project)
			return nil
		})
		return err
	}
	if err := member(); err != nil {
		return err
	}
	wake, err := a.liveEvents.subscribe(ctx, a.Store, project, user)
	if err != nil {
		return err
	}
	defer a.liveEvents.unsubscribe(project, wake)

	// Recheck after LISTEN and initialize one-shot deadlines for rooms
	// already active before this server had a subscriber.
	var rows []Object
	_, err = a.Store.read(ctx, func(q *Queries) any {
		q.Require(a.Store.liveMember(q, user), 404, "Not found")
		a.Store.member(q, user, project)
		rows = q.Rows(`select room_id,ended_at is not null as ended,
			floor(extract(epoch from clock_timestamp()-coalesce(ended_at,updated_at))*1000)::bigint as age
			from orka.live_rooms l where l.project_id=$1 and not (`+liveExpired+")", project)
		return nil
	})
	if err != nil {
		return err
	}
	a.liveEvents.seed(project, wake, rows)
	expiry := time.NewTimer(liveStreamLifetime(req.Header.Get("Authorization")))
	defer expiry.Stop()
	keepalive := time.NewTicker(12 * time.Second)
	defer keepalive.Stop()
	w.Header().Set("Content-Type", "text/event-stream")
	w.Header().Set("Cache-Control", "no-store, no-transform")
	w.Header().Set("X-Accel-Buffering", "no")
	controller := http.NewResponseController(w)
	write := func(frame string) bool {
		_ = controller.SetWriteDeadline(time.Now().Add(8 * time.Second))
		_, err := io.WriteString(w, frame+"\n\n")
		ok := err == nil && controller.Flush() == nil
		_ = controller.SetWriteDeadline(time.Time{})
		return ok
	}
	if !write("data: ready") {
		return nil
	}
	for {
		select {
		case <-ctx.Done():
			return nil
		case <-expiry.C:
			return nil
		case check, ok := <-wake:
			if !ok || !write("data: change") || (check && member() != nil) {
				return nil
			}
		case <-keepalive.C:
			if !write(": keepalive") {
				return nil
			}
		}
	}
}
