package server

import "strings"

// Only the managed build contains the private pilot. The public export
// ships with no participants. Never send the list to clients.
type livePilot map[string]bool

var managedLivePilot livePilot

func liveEmailKey(email string) string {
	return bytesHash([]byte(strings.ToLower(strings.TrimSpace(email))))
}

func (pilot livePilot) allows(email string) bool {
	return email != "" && pilot[liveEmailKey(email)]
}

func pilotForServer(managed bool, origin, addresses string) livePilot {
	if managed && !strings.HasPrefix(origin, "http://127.0.0.1:") {
		return managedLivePilot
	}
	pilot := livePilot{}
	for _, address := range strings.Split(addresses, ",") {
		if email, err := normalizeInvitationEmail(address); err == nil {
			pilot[liveEmailKey(email)] = true
		}
	}
	return pilot
}

// The existing account lookup refreshes the verified identity. Check it
// again for a queued writer, even when the host is making the request.
func (s *Store) liveMember(q *Queries, user string) bool {
	if len(s.livePilot) == 0 {
		return false
	}
	if allowed, found := q.liveMembers[user]; found {
		return allowed
	}
	if q.liveMembers == nil {
		q.liveMembers = map[string]bool{}
	}
	row := q.One("select email from orka.env_profiles where user_id=$1 and email_verified", user)
	allowed := s.livePilot.allows(text(row["email"]))
	q.liveMembers[user] = allowed
	return allowed
}
