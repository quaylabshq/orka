package server

import (
	"bytes"
	"net/url"
	"path"
	"strings"

	"github.com/yuin/goldmark"
	"github.com/yuin/goldmark/ast"
	markdowntext "github.com/yuin/goldmark/text"
	"github.com/yuin/goldmark/util"
)

var skillMarkdown = goldmark.DefaultParser()

func (s *Store) checkSkillLinks(q *Queries, project string, current, incoming Object) {
	if current["kind"] != "skill" || flag(incoming["deleted"]) {
		return
	}
	files := fileMap(incoming)
	removed := map[string]bool{}
	for name := range fileMap(current) {
		if files[name] == nil {
			removed[name] = true
		}
	}
	if len(removed) == 0 {
		return
	}
	// Scope the check to known package members. Relative links can also
	// describe paths in the caller's workspace or in generated output.
	body := s.readBlob(q, project, text(files["SKILL.md"]["hash"]))
	if missing := skillLinkToRemovedFile(body, removed); missing != "" {
		q.Require(false, 400, "Skill still links to removed package file: "+missing)
	}
}

func skillMarkdownBody(data []byte) []byte {
	data = bytes.TrimPrefix(data, []byte("\xef\xbb\xbf"))
	first, rest, _ := bytes.Cut(data, []byte("\n"))
	if !bytes.Equal(bytes.TrimRight(first, " \t\r"), []byte("---")) {
		return data
	}
	// Recognize the conventional skill frontmatter delimiters and a
	// skill metadata field. An ordinary leading thematic break is prose.
	hasSkillField := false
	headerSize := 0
	for len(rest) != 0 && headerSize <= 32_768 {
		line, next, _ := bytes.Cut(rest, []byte("\n"))
		switch string(bytes.TrimRight(line, " \t\r")) {
		case "---":
			if hasSkillField {
				return next
			}
			return data
		}
		key, _, field := bytes.Cut(line, []byte(":"))
		if field {
			switch string(bytes.TrimRight(key, " \t")) {
			case "name", "description":
				hasSkillField = true
			}
		}
		headerSize += len(line) + 1
		rest = next
	}
	return data
}

func skillLinkToRemovedFile(body []byte, removed map[string]bool) string {
	root := skillMarkdown.Parse(markdowntext.NewReader(skillMarkdownBody(body)))
	var missing string
	_ = ast.Walk(root, func(node ast.Node, entering bool) (ast.WalkStatus, error) {
		if !entering {
			return ast.WalkContinue, nil
		}
		var raw []byte
		switch link := node.(type) {
		case *ast.Link:
			raw = link.Destination
		case *ast.Image:
			raw = link.Destination
		default:
			return ast.WalkContinue, nil
		}
		target, err := url.Parse(string(util.URLEscape(raw, true)))
		if err == nil && target.Scheme == "" && target.Host == "" && !strings.HasPrefix(target.Path, "/") {
			name := path.Clean(target.Path)
			if removed[name] {
				missing = name
				return ast.WalkStop, nil
			}
		}
		return ast.WalkContinue, nil
	})
	return missing
}
