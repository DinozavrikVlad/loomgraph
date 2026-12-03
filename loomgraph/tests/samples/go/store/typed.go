package store

import "bytes"

type Index struct {
	store *Store
	buf   bytes.Buffer
}

func (x *Index) ByField() {
	x.store.Save()
}

func (x *Index) ExternalField() {
	_ = x.buf.String()
}

func ByVar() {
	var other Store
	other.write()
}

func ByFirstResult() {
	opened, err := Open()
	opened.Save()
	_ = err.Error()
}

func Open() (*Store, error) {
	return New("x"), nil
}

func helper() {}

type stores []*Store

func (s stores) Last() *Store { return s[len(s)-1] }

func ByRange(all []*Store) {
	for _, s := range all {
		s.Save()
	}
}

func ByIndex(all stores) {
	all[0].write()
}

func NewIndex() *Index { return &Index{} }

func ByResultField() {
	NewIndex().store.Save()
}

type label string

func (l label) String() string { return string(l) }
