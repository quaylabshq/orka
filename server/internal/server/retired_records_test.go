package server

import (
	"context"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
)

func TestRetiredEnvironmentRoutesAreNotDispatched(t *testing.T) {
	for _, mode := range []string{"cloud", "self-hosted"} {
		t.Run(mode, func(t *testing.T) {
			api := NewAPI(&Store{}, AuthSettings{Mode: mode}, "")
			api.Authenticate = func(context.Context, string) (string, error) {
				return newID(), nil
			}
			for _, route := range []struct{ method, path string }{
				{http.MethodGet, "/v2/env/capabilities"},
				{http.MethodPost, "/v2/env/action"},
				{http.MethodGet, "/v2/instance"},
			} {
				req := httptest.NewRequestWithContext(t.Context(), route.method, route.path, strings.NewReader("{}"))
				req.Header.Set("Authorization", "Bearer synthetic-account-token")
				got := httptest.NewRecorder()
				api.ServeHTTP(got, req)
				want := http.StatusNotFound
				if route.path == "/v2/instance" {
					want = http.StatusOK
				}
				if got.Code != want {
					t.Fatalf("%s %s: got %d, want %d", route.method, route.path, got.Code, want)
				}
			}
		})
	}
}
