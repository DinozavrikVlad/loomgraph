package main

import (
	"fmt"

	"example.com/sample/store"
	"github.com/acme/log"
)

const Limit = 3

func main() {
	s := store.New("x")
	s.Save()
	helper()
	fmt.Println(s)
	log.Info("done")
}

func helper() {}
