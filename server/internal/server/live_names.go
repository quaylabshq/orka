package server

import "strings"

func placeholderName(id string) string {
	return "Member " + id[:min(8, len(id))]
}

// The account label can be an address when the identity provider supplied
// no name. Use only its username. Do the same for old placeholder profiles.
func liveDisplayName(user string, row Object) string {
	for _, key := range []string{"display_name", "label", "email"} {
		if key == "email" && !flag(row["email_verified"]) {
			continue
		}
		name, _, _ := strings.Cut(strings.TrimPrefix(trim(text(row[key])), "@"), "@")
		if name = trim(name); name != "" && name != placeholderName(user) && name != user {
			return name
		}
	}
	return "Teammate"
}

func (r *liveRoom) authorName(user string) string {
	row := r.q.One(`select p.display_name,e.label,e.email,e.email_verified
		from orka.members m left join orka.profiles p on p.user_id=m.user_id
		left join orka.env_profiles e on e.user_id=m.user_id
		where m.project_id=$1 and m.user_id=$2`, r.project, user)
	return liveDisplayName(user, row)
}

// Resolve placeholders in the read and archive projections. The original
// live_messages rows must stay stable when a host retries publication.
func (r *liveRoom) projectedName(entry Object) string {
	user, name := text(entry["authorId"]), text(entry["authorName"])
	if user == "" || name != placeholderName(user) {
		return name
	}
	r.loadPeople()
	for _, person := range r.people {
		if person["userId"] == user {
			return text(person["name"])
		}
	}
	return "Teammate"
}

func (r *liveRoom) resolveNames(entries []Object) {
	for _, entry := range entries {
		if name := r.projectedName(entry); name != "" {
			entry["authorName"] = name
		}
	}
}
