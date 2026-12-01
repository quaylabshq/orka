package server

import "testing"

func TestSkillLinkToRemovedFile(t *testing.T) {
	removed := map[string]bool{"references/guide.md": true, "assets/example image.png": true, "references/guide(1).md": true}
	for _, tc := range []struct{ name, body, missing string }{
		{"ordinary link", "Read [the guide](./references/guide.md#start).", "references/guide.md"},
		{"reference link", "[the guide][ref]\n\n[ref]: references/guide.md", "references/guide.md"},
		{"escaped filename", `[guide](references/guide\(1\).md)`, "references/guide(1).md"},
		{"character reference", "[guide](references/guide&#x2e;md)", "references/guide.md"},
		{"metadata example", "--- \r\nname: guide\r\ndescription : Example [guide](references/guide.md)\r\n---\t\r\n# Body", ""},
		{"body after metadata", "---\nname: guide\n---\n[guide](references/guide.md)", "references/guide.md"},
		{"thematic break", "---\n[guide](references/guide.md)\n\n---", "references/guide.md"},
		{"packaged image", "![preview](assets/example%20image.png)", "assets/example image.png"},
		{"external path", "[guide](https://example.test/references/guide.md)", ""},
		{"parent project path", "[guide](../references/guide.md)", ""},
		{"independent workspace file", "[README](README.md)", ""},
		{"example code", "```md\n[guide](references/guide.md)\n```", ""},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if got := skillLinkToRemovedFile([]byte(tc.body), removed); got != tc.missing {
				t.Fatalf("missing link = %q, want %q", got, tc.missing)
			}
		})
	}
}
