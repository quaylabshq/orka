package server

import (
	_ "embed"
	"html/template"
	"net/mail"
	"strings"
)

const emailBrand = "Thencee"

//go:embed templates/email.html
var emailSource string

// Keep GoTrue's own placeholders literal in the SMTP sign-in template.
var emailTemplate = template.Must(template.New("email").Delims("[[", "]]").
	Funcs(template.FuncMap{"outlook": outlookEmailHTML}).Parse(emailSource))

// html/template strips literal comments. Wrap only static Outlook markup in the template.
func outlookEmailHTML(markup string) template.HTML {
	return template.HTML("<!--[if mso]>" + markup + "<![endif]-->")
}

type emailHTML struct {
	Heading, Description       string
	Code, URL, Action, Details string
	Instructions               string
	Greeting, Signature, Reply string
	Projects, Paragraphs       []string
	GoTrue, ActionIsLink       bool
}

func (body emailHTML) document() (string, error) {
	var output strings.Builder
	err := emailTemplate.Execute(&output, body)
	return strings.TrimSuffix(output.String(), "\n"), err
}

func resendSender(value string) (string, error) {
	sender, err := mail.ParseAddress(value)
	if err != nil {
		return "", err
	}
	// Resend expects the From mailbox to match the configured sending domain.
	sender.Name = ""
	return emailBrand + " " + sender.String(), nil
}
