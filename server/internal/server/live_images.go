package server

import (
	"bytes"
	"encoding/base64"
	"image/jpeg"
	"strings"
)

const (
	livePromptImageLimit = 512 << 10
	liveQueueImageLimit  = 2 << 20
	liveRoomImageLimit   = 8 << 20
)

func validateLiveImages(images []string) error {
	total := 0
	for _, url := range images {
		total += len(url)
		if total > livePromptImageLimit {
			return &HTTPError{Status: 413, Message: "Attach smaller images"}
		}
		encoded, ok := strings.CutPrefix(url, "data:image/jpeg;base64,")
		if !ok || strings.ContainsAny(encoded, "\r\n") {
			return bad("Attach a JPEG image")
		}
		raw, err := base64.StdEncoding.Strict().DecodeString(encoded)
		if err != nil || !bytes.HasSuffix(raw, []byte{0xff, 0xd9}) {
			return bad("Invalid JPEG data")
		}
		config, err := jpeg.DecodeConfig(bytes.NewReader(raw))
		if err != nil || config.Width < 1 || config.Height < 1 || config.Width > 1600 || config.Height > 1600 {
			return bad("Attach images up to 1600 pixels per side")
		}
		if _, err := jpeg.Decode(bytes.NewReader(raw)); err != nil {
			return bad("Invalid JPEG data")
		}
	}
	return nil
}

// The room lock serializes the budget with edits, cancellations and claims.
// Count encoded bytes, which determine the size of each snapshot.
func (r *liveRoom) allowImages(id string, images []string) bool {
	if len(images) == 0 {
		return true
	}
	if !r.q.Require(flag(r.row["supports_images"]), 409, "This session cannot receive images") {
		return false
	}
	usage := r.q.One(`select sum(size) as total, sum(size) filter(where status <> 'sent') as pending
		from (select status,octet_length(array_to_string(images,'')) as size from orka.live_commands
			where project_id=$1 and room_id=$2 and id<>$3 and cardinality(images)>0) sizes`, r.project, r.id, id)
	size := int64(0)
	for _, url := range images {
		size += int64(len(url))
	}
	return r.q.Require(number(usage["pending"])+size <= liveQueueImageLimit, 429, "Wait for queued images to send") &&
		r.q.Require(number(usage["total"])+size <= liveRoomImageLimit, 413, "This session reached its image limit")
}

// Only an attributed, finalized message can carry images from the writer's
// accepted prompt. The host never needs to upload those bytes a second time.
func (r *liveRoom) attachImages(messages []Object) {
	ids := []string{}
	byID := map[string]Object{}
	for _, msg := range messages {
		if id := text(msg["commandId"]); id != "" {
			byID[id] = msg
			ids = append(ids, id)
		}
	}
	if len(ids) == 0 {
		return
	}
	for _, row := range r.q.Rows(`select id,images from orka.live_commands where project_id=$1 and room_id=$2
		and id=any($3) and cardinality(images)>0`, r.project, r.id, ids) {
		byID[text(row["id"])]["images"] = row["images"]
	}
}
