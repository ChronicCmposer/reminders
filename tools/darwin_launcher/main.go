package main

import (
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"syscall"
)

type launcherArgs struct {
	loader  string
	libDirs []string
	binary  string
	args    []string
}

func parseLauncherArgs(args []string) (launcherArgs, error) {
	var parsed launcherArgs
	var afterDash []string
	foundDash := false
	for i := 0; i < len(args); i++ {
		arg := args[i]
		if foundDash {
			afterDash = append(afterDash, arg)
			continue
		}
		switch arg {
		case "--loader":
			if i+1 >= len(args) {
				return parsed, fmt.Errorf("missing value for --loader")
			}
			i++
			parsed.loader = args[i]
		case "--lib":
			if i+1 >= len(args) {
				return parsed, fmt.Errorf("missing value for --lib")
			}
			i++
			parsed.libDirs = append(parsed.libDirs, args[i])
		case "--":
			foundDash = true
		default:
			return parsed, fmt.Errorf("unknown argument %q", arg)
		}
	}
	if parsed.loader == "" {
		return parsed, fmt.Errorf("missing --loader")
	}
	if !foundDash {
		return parsed, fmt.Errorf("missing --")
	}
	if len(afterDash) == 0 {
		return parsed, fmt.Errorf("missing executable after --")
	}
	parsed.binary = afterDash[0]
	parsed.args = afterDash[1:]
	return parsed, nil
}

func main() {
	parsed, err := parseLauncherArgs(os.Args[1:])
	if err != nil {
		fmt.Fprintln(os.Stderr, "darwin_launcher:", err)
		os.Exit(2)
	}
	libDirs := []string{filepath.Dir(parsed.loader)}
	libDirs = append(libDirs, parsed.libDirs...)
	libraryPath := strings.Join(libDirs, ":")
	argv := []string{parsed.loader, "--library-path", libraryPath, parsed.binary}
	argv = append(argv, parsed.args...)
	if err := syscall.Exec(parsed.loader, argv, os.Environ()); err != nil {
		fmt.Fprintln(os.Stderr, "darwin_launcher:", err)
		os.Exit(1)
	}
}
