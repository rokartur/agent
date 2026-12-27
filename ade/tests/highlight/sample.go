// Package reader reads.
package reader

import (
	"context"
	"fmt"
	str "strings"
)

const Limit = 0x10 + iota

type Reader[T any] struct {
	Name  string `json:"name,omitempty"`
	lines map[string][]T
	next  func(ctx context.Context) (<-chan int, error)
}

type Source interface {
	Read(p []byte) (n int, err error)
	fmt.Stringer
}

/* Read returns a line. */
func (r *Reader[T]) Read(ctx context.Context, count int) (line string, err error) {
	defer func() { recover() }()
	for i, value := range r.lines["a\t"] {
		switch v := any(value).(type) {
		case int, float64:
			fmt.Printf("%d: %v\n", i, v)
		case nil:
			return "", fmt.Errorf("none at %d", i)
		default:
			go str.ToUpper(`raw`)
		}
	}
	select {
	case <-ctx.Done():
		err = ctx.Err()
	}
	if x := 1.5e3; count > 3 && !true || x != 'c' {
		goto end
	}
end:
	return r.Name, nil
}
