package server

import (
	"regexp"
	"strings"
)

// These whole-document forms are scoped measurements. A measurement for one
// environment or explicitly named service cannot retire a measurement for another
// by omission. Arbitrary Markdown, modifiers and cross-scope constraints stay
// with the normal resolver. Keep the original bytes for both measurements.
const quantity = `(?:[0-9]{1,9}(?:\.[0-9]+)?|one|two|three|four|five|six|seven|eight|nine|ten|fifteen|thirty|sixty)`
const unit = `(?:seconds?|minutes?|hours?|days?|weeks?|bytes?|kilobytes?|megabytes?|gigabytes?)`
const environment = `(development|staging|production|test)`
const identifier = `([a-z][a-z0-9_-]{0,39})`

var (
	envSchedule   = regexp.MustCompile(`^The ` + environment + ` ` + identifier + ` runs every ` + quantity + ` ` + unit + `\.$`)
	namedCapacity = regexp.MustCompile(`^The ` + "`" + identifier + "`" + ` service uses (?:a|an) ` + quantity + `-` + unit + ` ` + identifier + `\.$`)
)

type measuredFact struct {
	domain, subject, property string
}

var proseCapacity = regexp.MustCompile(`^The ` + identifier + ` service uses (?:a|an) ` + quantity + `-` + unit + ` ` + identifier + `\.$`)

func scopedMeasurement(body string, admitProseName bool) (measuredFact, bool) {
	body = strings.TrimSuffix(strings.TrimSuffix(body, "\n"), "\r")
	if len(body) > 256 {
		return measuredFact{}, false
	}
	if fields := envSchedule.FindStringSubmatch(body); fields != nil {
		return measuredFact{"environment", fields[1], fields[2] + ".interval"}, true
	}
	if fields := namedCapacity.FindStringSubmatch(body); fields != nil {
		// Unquoted English descriptions (e.g. "the primary service") are not
		// stable identifiers. A service name must be supplied as a literal.
		return measuredFact{"service", fields[1], fields[2]}, true
	}
	if admitProseName {
		if fields := proseCapacity.FindStringSubmatch(body); fields != nil {
			return measuredFact{"service", fields[1], fields[2]}, true
		}
	}
	return measuredFact{}, false
}

func independentMeasurements(base, current, incoming string, admitProseName bool) bool {
	// Replaying the base is a no-op. A one-sided rename is not evidence that
	// two editors independently recorded facts for different scopes.
	if strings.TrimSpace(base) == strings.TrimSpace(current) || strings.TrimSpace(base) == strings.TrimSpace(incoming) {
		return false
	}
	b, okBase := scopedMeasurement(base, admitProseName)
	c, okCurrent := scopedMeasurement(current, admitProseName)
	n, okIncoming := scopedMeasurement(incoming, admitProseName)
	return okBase && okCurrent && okIncoming && b.domain == c.domain && c.domain == n.domain &&
		b.property == c.property && c.property == n.property && c.subject != n.subject &&
		(b.subject == c.subject || b.subject == n.subject)
}

// A short document can carry independent evidence for another check, even if
// a general-purpose four-way decision abstained. Scope names in unquoted prose
// and the meaning of an appended sentence still need explicit verification.
func scopedProposal(base, current, incoming string) string {
	if independentMeasurements(base, current, incoming, true) {
		return "keep_both"
	}
	// Only an intact original statement followed by another complete sentence
	// qualifies. If shortening the accepted base removed that sentence, its
	// removal might be deliberate.
	c, n := strings.TrimSpace(current), strings.TrimSpace(incoming)
	if len(c)+len(n)+len(base) > 2048 || strings.ContainsAny(c+n, "\n\r") {
		return ""
	}
	extends := func(short, long string) bool {
		return len(short) >= 12 && strings.HasSuffix(short, ".") && strings.HasSuffix(long, ".") &&
			strings.HasPrefix(long, short+" ") && strings.TrimSpace(base) != long
	}
	if extends(c, n) {
		return "accept_incoming"
	}
	if extends(n, c) {
		return "keep_current"
	}
	return ""
}
