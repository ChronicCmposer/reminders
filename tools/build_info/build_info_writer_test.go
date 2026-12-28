package main

import (
	"os"
	"path/filepath"
	"testing"
)

func writeStatus(t *testing.T, dir, name, contents string) string {
	t.Helper()
	path := filepath.Join(dir, name)
	if err := os.WriteFile(path, []byte(contents), 0o644); err != nil {
		t.Fatal(err)
	}
	return path
}

func TestExecuteRendersCommitAndBuildTime(t *testing.T) {
	dir := t.TempDir()
	stable := writeStatus(t, dir, "stable-status.txt", "STABLE_GIT_TAG v1.2.3\nSTABLE_GIT_COMMIT abc123\n")
	volatile := writeStatus(t, dir, "volatile-status.txt", "BUILD_TIMESTAMP 1700000000\n")
	out := filepath.Join(dir, "BUILD-INFO")
	if err := execute([]string{stable, volatile, out}); err != nil {
		t.Fatalf("execute: %v", err)
	}
	data, err := os.ReadFile(out)
	if err != nil {
		t.Fatal(err)
	}
	want := "commit=abc123\nbuild_time=2023-11-14T22:13:20Z\n"
	if string(data) != want {
		t.Fatalf("BUILD-INFO = %q, want %q", string(data), want)
	}
}

func TestExecuteUsesUnknownPlaceholders(t *testing.T) {
	dir := t.TempDir()
	stable := writeStatus(t, dir, "stable-status.txt", "")
	volatile := writeStatus(t, dir, "volatile-status.txt", "")
	out := filepath.Join(dir, "BUILD-INFO")
	if err := execute([]string{stable, volatile, out}); err != nil {
		t.Fatalf("execute: %v", err)
	}
	data, err := os.ReadFile(out)
	if err != nil {
		t.Fatal(err)
	}
	want := "commit=unknown\nbuild_time=unknown\n"
	if string(data) != want {
		t.Fatalf("BUILD-INFO = %q, want %q", string(data), want)
	}
}

func TestRunRejectsInvalidArguments(t *testing.T) {
	if code := run([]string{"only"}, os.Stderr); code == 0 {
		t.Fatalf("run returned 0, want nonzero")
	}
}
