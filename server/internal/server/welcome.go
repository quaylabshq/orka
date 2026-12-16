package server

import (
	"context"
	"io"
	"log"
	"net/http"
	"strings"
	"time"
)

const welcomeSubject = "Welcome to Thencee"

// Orka Cloud's managed build sets these in staff_managed.go, which the public
// export leaves out.
var welcomeFrom, welcomeReplyTo, welcomeCallURL, welcomeSenderName, welcomeCofounderName string

// Only Orka Cloud welcomes people; a self-hosted operator's members never hear from us.
func (a *API) welcomeEnabled() bool {
	return welcomeFrom != "" && a.Settings.Mode == "cloud" && a.Settings.EmailProvider == "resend" && a.Environment["RESEND_API_KEY"] != ""
}

// claimWelcome marks the welcome as sent before it goes out, so concurrent and
// repeat sign-ins can never send it twice. A failed send is logged, not retried.
func (a *API) claimWelcome(q *Queries, user, accountCreatedAt string) string {
	if !a.welcomeEnabled() {
		return ""
	}
	createdAt, err := time.Parse(time.RFC3339, accountCreatedAt)
	if err != nil {
		return ""
	}
	row := q.One(`update orka.env_profiles set welcome_email_sent_at=now()
		where user_id=$1 and welcome_email_sent_at is null and email is not null
		and $2::timestamptz >= (select started_at from orka.welcome_email_rollout where singleton)
		returning email`, user, createdAt)
	return text(row["email"])
}

// welcomeFirstName reads only real-name metadata; GitHub logins and email
// addresses are not names, so those people get a plain "Hey,".
func welcomeFirstName(metadata Object) string {
	username := strings.TrimPrefix(trim(text(metadata["user_name"])), "@")
	preferred := strings.TrimPrefix(trim(text(metadata["preferred_username"])), "@")
	for _, key := range []string{"full_name", "name"} {
		name := trim(text(metadata[key]))
		parts := strings.Fields(name)
		if len(parts) == 0 || strings.Contains(parts[0], "@") || strings.EqualFold(name, username) || strings.EqualFold(name, preferred) {
			continue
		}
		return parts[0]
	}
	return ""
}

func welcomeContent(firstName string) (string, emailHTML) {
	greeting := "Hey,"
	if firstName != "" {
		greeting = "Hey " + firstName + ","
	}
	paragraphs := []string{
		welcomeSenderName + " here. I’m building Thencee with " + welcomeCofounderName + ". Thanks for giving it a try.",
		"I’d love to hear what brought you here. What does your team keep having to explain to its AI tools?",
		"If you’d like help setting up your first shared project, I’m happy to walk through it with you.",
	}
	const action = "Book a 30-minute setup call"
	const reply = "You can also reply to this email. It comes straight to me."
	plain := strings.Join([]string{greeting, strings.Join(paragraphs, "\n\n"), action + ": " + welcomeCallURL, reply, "Cheers,\n" + welcomeSenderName}, "\n\n") + "\n"
	return plain, emailHTML{
		Heading: welcomeSubject, Greeting: greeting, Paragraphs: paragraphs, Action: action,
		ActionIsLink: true, URL: welcomeCallURL, Reply: reply, Signature: welcomeSenderName,
	}
}

// sendWelcome runs off the request path: sign-in never waits on Resend.
func (a *API) sendWelcome(user, address, firstName string) {
	a.welcomes.Add(1)
	go func() {
		defer a.welcomes.Done()
		base := a.Environment["RESEND_API_URL"]
		if base == "" {
			base = "https://api.resend.com"
		}
		plain, content := welcomeContent(firstName)
		document, err := content.document()
		if err != nil {
			log.Printf("welcome_email_failed user=%s error=%q", user, err.Error())
			return
		}
		payload := Object{"from": welcomeFrom, "to": address, "reply_to": welcomeReplyTo, "subject": welcomeSubject, "text": plain, "html": document}
		response, err := requestHTTP(context.Background(), http.MethodPost, strings.TrimSuffix(base, "/")+"/emails", jsonBytes(payload), http.Header{"Authorization": {"Bearer " + a.Environment["RESEND_API_KEY"]}, "Content-Type": {"application/json"}, "Idempotency-Key": {"orka-welcome-" + user}}, 10*time.Second)
		if err != nil {
			log.Printf("welcome_email_failed user=%s error=%q", user, err.Error())
			return
		}
		defer response.Body.Close()
		if response.StatusCode < 200 || response.StatusCode >= 300 {
			detail, _ := io.ReadAll(io.LimitReader(response.Body, 2000))
			log.Printf("welcome_email_failed user=%s status=%d body=%q", user, response.StatusCode, detail)
			return
		}
		_, _ = io.Copy(io.Discard, response.Body)
	}()
}
