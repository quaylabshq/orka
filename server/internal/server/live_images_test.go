package server

import (
	"bytes"
	"encoding/base64"
	"image"
	"image/jpeg"
	"net/http"
	"slices"
	"strings"
	"testing"
)

func liveImageFixture(t *testing.T, width, height int) string {
	t.Helper()
	img := image.NewGray(image.Rect(0, 0, width, height))
	for i := range img.Pix {
		img.Pix[i] = byte(i*i + i/7)
	}
	var encoded bytes.Buffer
	if err := jpeg.Encode(&encoded, img, nil); err != nil {
		t.Fatal(err)
	}
	return "data:image/jpeg;base64," + base64.StdEncoding.EncodeToString(encoded.Bytes())
}

func TestLiveImageValidation(t *testing.T) {
	image := liveImageFixture(t, 1600, 1)
	if err := validateLiveImages([]string{image}); err != nil {
		t.Fatal(err)
	}
	for _, url := range []string{
		liveImageFixture(t, 1601, 1), liveImageFixture(t, 1, 1601),
		strings.Replace(image, "jpeg", "png", 1), image + "\n", "data:image/jpeg;base64,AAAA/9k=",
		"https://example.test/screenshot.jpg", "file:///private/image.jpg",
	} {
		if err := validateLiveImages([]string{url}); err == nil {
			t.Fatal("accepted an invalid prompt image")
		}
	}
}

func TestLiveImageQueueAndDelivery(t *testing.T) {
	f := newLiveFixture(t)
	caps := f.request(t, http.MethodGet, "/v2/projects/capabilities", f.owner, nil, 200)
	if number(caps["liveSessionImages"]) != 1 || number(caps["liveSessionRename"]) != 1 {
		t.Fatal("missing pilot capabilities")
	}
	f.call(f.owner, "create", f.create, 200)
	id := newID()
	images := []string{liveImageFixture(t, 24, 30), liveImageFixture(t, 60, 26)}
	prompt := merge(f.room, Object{"id": id, "text": "Review these diagrams.", "images": images})
	f.call(f.writer, "queue", prompt, 409)
	stream := f.subscribe(f.api, f.reader, false)
	f.call(f.owner, "publish", merge(f.publish, Object{"supportsImages": true}), 200)
	stream.expect("data: change")
	if !flag(field(f.call(f.writer, "read", f.room, 200)["room"], "supportsImages")) {
		t.Fatal("missing image support")
	}
	f.call(f.reader, "queue", prompt, 403)
	f.call(f.writer, "queue", merge(prompt, Object{"images": []string{"file:///private/image.jpg"}}), 400)
	f.call(f.writer, "queue", merge(prompt, Object{"images": []string{images[0], images[0], images[0], images[0], images[0]}}), 400)
	f.call(f.writer, "queue", merge(prompt, Object{"images": []string{images[0], strings.Repeat("a", livePromptImageLimit)}}), 413)
	f.call(f.writer, "queue", prompt, 200)
	f.call(f.writer, "queue", prompt, 200)
	f.call(f.writer, "queue", merge(prompt, Object{"images": images[:1]}), 409)
	if !slices.Equal(stringsOf(f.command(id)["images"]), images) {
		t.Fatal("lost image order")
	}
	edit := merge(f.room, Object{"id": id, "text": "Compare the labels.", "revision": 1})
	f.call(f.owner, "edit", merge(edit, Object{"images": []string{}}), 403)
	f.call(f.writer, "edit", edit, 200)
	if !slices.Equal(stringsOf(f.command(id)["images"]), images) {
		t.Fatal("a text-only edit removed the images")
	}
	f.call(f.writer, "edit", merge(edit, Object{"images": []string{}, "revision": 2}), 200)
	if f.command(id)["images"] != nil {
		t.Fatal("an explicit removal retained the images")
	}
	f.call(f.writer, "edit", merge(edit, Object{"images": images[1:], "revision": 3}), 200)
	f.call(f.owner, "steer", merge(f.room, Object{"id": id, "turnId": "turn-A", "revision": 4}), 200)
	claimed := f.call(f.owner, "claim", merge(f.host, Object{"id": id, "turnId": "turn-A", "revision": 5}), 200)
	if _, err := ValidateContract("liveClaimResult", claimed); err != nil {
		t.Fatal(err)
	}
	if !slices.Equal(stringsOf(field(claimed["command"], "images")), images[1:]) {
		t.Fatal("delivery did not use the latest images")
	}
	f.call(f.owner, "receipt", merge(f.host, Object{"id": id, "status": "sent"}), 200)
	message := Object{"role": "user", "commandId": id, "text": edit["text"]}
	f.call(f.owner, "publish", merge(f.publish, Object{"messages": []Object{merge(message, Object{"images": images})}}), 400)
	for range 2 {
		f.call(f.owner, "publish", merge(f.publish, Object{"messages": []Object{message}}), 200)
	}
	view := f.call(f.reader, "read", merge(f.room, Object{"cursor": 1}), 200)
	if _, err := ValidateContract("liveSnapshot", view); err != nil {
		t.Fatal(err)
	}
	rows := array(view["messages"])
	if len(rows) != 1 || !slices.Equal(stringsOf(field(rows[0], "images")), images[1:]) || field(rows[0], "authorId") != f.writer {
		t.Fatal("the finalized message did not receive its attributed images")
	}
	if field(array(view["commands"])[0], "images") != nil {
		t.Fatal("resending delivered images in each heartbeat")
	}
}

func TestLiveImageBudgets(t *testing.T) {
	f := newLiveFixture(t)
	f.call(f.owner, "create", merge(f.create, Object{"supportsImages": true}), 200)
	url := liveImageFixture(t, 600, 600)
	count := liveQueueImageLimit / len(url)
	if count < 5 || count > 63 {
		t.Fatalf("unexpected fixture size %d", len(url))
	}
	seed := func(n int, status string) {
		f.exec(`insert into orka.live_commands(project_id,room_id,id,author_id,author_name,prompt,initial_hash,images,status)
        select $1,$2,gen_random_uuid(),$3,'Sam','Inspect','hash',array[$4::text],$5 from generate_series(1,$6::int)`,
			f.project, f.room["roomId"], f.writer, url, status, n)
	}
	seed(count, "queued")
	cmd := merge(f.room, Object{"id": newID(), "text": "Compare.", "images": []string{url}})
	f.call(f.writer, "queue", cmd, 429)
	f.exec("delete from orka.live_commands where project_id=$1", f.project)
	f.call(f.writer, "queue", cmd, 200)
	f.call(f.writer, "cancel", merge(f.room, Object{"id": cmd["id"], "revision": 1}), 200)
	if f.command(cmd["id"])["images"] != nil {
		t.Fatal("canceled images remain visible")
	}
	f.call(f.writer, "queue", merge(cmd, Object{"id": newID()}), 200)
	f.call(f.owner, "publish", merge(f.publish, Object{"supportsImages": false}), 200)
	f.exec("delete from orka.live_commands where project_id=$1 and cardinality(images)=0", f.project)
	if len(array(f.call(f.reader, "read", f.room, 200)["commands"])) != 0 {
		t.Fatal("images survived cancellation or loss of support")
	}
	f.call(f.owner, "publish", merge(f.publish, Object{"supportsImages": true}), 200)
	seed(liveRoomImageLimit/len(url), "sent")
	f.call(f.writer, "queue", cmd, 413)
	f.queue(f.writer, "Text remains available.")
}
