package agent

import (
	"bytes"
	"strings"
)

const removedKey = "[key removed]"

// redactor removes a key from a stream, also when two pieces share it. It holds
// back only bytes that may be the start of the key, so other text is not delayed.
type redactor struct {
	key  []byte
	held []byte
}

func (r *redactor) clean(piece []byte) []byte {
	if len(r.key) == 0 {
		return bytes.Clone(piece)
	}
	text := bytes.ReplaceAll(append(r.held, piece...), r.key, []byte(removedKey))
	end := len(text) - startOfKey(text, r.key)
	r.held = bytes.Clone(text[end:])
	return text[:end]
}

func (r *redactor) rest() []byte {
	rest := r.held
	r.held = nil
	return rest
}

func startOfKey(text, key []byte) int {
	for length := min(len(key)-1, len(text)); length > 0; length-- {
		if bytes.HasSuffix(text, key[:length]) {
			return length
		}
	}
	return 0
}

func (p Provider) hideKey(text string) string {
	if p.key == "" {
		return text
	}
	return strings.ReplaceAll(text, p.key, removedKey)
}

type keylessError struct {
	text string
	err  error
}

func (e keylessError) Error() string { return e.text }
func (e keylessError) Unwrap() error { return e.err }

func (p Provider) hideKeyIn(err error) error {
	if err == nil {
		return nil
	}
	return keylessError{text: p.hideKey(err.Error()), err: err}
}
