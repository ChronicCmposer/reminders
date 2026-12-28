package main

import (
	"bufio"
	"fmt"
	"io"
	"os"
	"strconv"
	"strings"
	"time"
)

func main() {
	os.Exit(run(os.Args[1:], os.Stderr))
}

func run(args []string, stderr io.Writer) int {
	if err := execute(args); err != nil {
		fmt.Fprintln(stderr, "build_info_writer:", err)
		return 1
	}
	return 0
}

func execute(args []string) error {
	if len(args) != 3 {
		return fmt.Errorf("usage: build_info_writer <stable-status.txt> <volatile-status.txt> <output>")
	}
	stable, err := parseStatusFile(args[0])
	if err != nil {
		return err
	}
	volatile, err := parseStatusFile(args[1])
	if err != nil {
		return err
	}
	output := render(stable, volatile)
	if err := os.WriteFile(args[2], []byte(output), 0o644); err != nil {
		return fmt.Errorf("write %s: %w", args[2], err)
	}
	return nil
}

func render(stable, volatile map[string]string) string {
	commit := nonEmptyOr(stable["STABLE_GIT_COMMIT"], "unknown")
	buildTime := "unknown"
	if raw := volatile["BUILD_TIMESTAMP"]; raw != "" {
		if seconds, err := strconv.ParseInt(raw, 10, 64); err == nil {
			buildTime = time.Unix(seconds, 0).UTC().Format(time.RFC3339)
		} else {
			buildTime = raw
		}
	}
	return fmt.Sprintf("commit=%s\nbuild_time=%s\n", commit, buildTime)
}

func parseStatusFile(path string) (map[string]string, error) {
	file, err := os.Open(path)
	if err != nil {
		return nil, fmt.Errorf("open %s: %w", path, err)
	}
	defer file.Close()

	statuses := make(map[string]string)
	scanner := bufio.NewScanner(file)
	for scanner.Scan() {
		line := scanner.Text()
		if line == "" {
			continue
		}
		key, value, found := strings.Cut(line, " ")
		if !found {
			continue
		}
		statuses[key] = value
	}
	if err := scanner.Err(); err != nil {
		return nil, fmt.Errorf("read %s: %w", path, err)
	}
	return statuses, nil
}

func nonEmptyOr(value, fallback string) string {
	if value == "" {
		return fallback
	}
	return value
}
