package store

const Max = 5

type Store struct {
	path string
}

type Saver interface {
	Save() error
}

func New(path string) *Store {
	return &Store{path: path}
}

func (s *Store) Save() error {
	return s.write()
}
