package main

import (
	"fmt"

	"example.com/sample/store"
	"github.com/acme/log" // gate: a sample of an import from outside the tree, never built
)

const Limit = 3

func main() {
	s := store.New("x")
	s.Save()
	helper()
	fmt.Println(s, store.Max)
	log.Info("done")
}

func helper() {}
