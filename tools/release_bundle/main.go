package main

import (
	"fmt"
	"os"
)

func main() {
	if err := runCLI(os.Args[1:]); err != nil {
		fmt.Fprintln(os.Stderr, "release_bundle:", err)
		os.Exit(1)
	}
}

func runCLI(args []string) error {
	if len(args) > 0 && args[0] == "assemble" {
		return runAssemble(args[1:])
	}
	return fmt.Errorf("usage: release_bundle assemble ...")
}
