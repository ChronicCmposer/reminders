package main

import (
	"crypto/sha256"
	"encoding/hex"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func writeTestFile(t *testing.T, path, contents string) {
	t.Helper()
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(path, []byte(contents), 0o644); err != nil {
		t.Fatal(err)
	}
}

func TestAssembleCopiesMembersAndWritesHashes(t *testing.T) {
	root := t.TempDir()
	srcA := filepath.Join(root, "deploy-src")
	srcB := filepath.Join(root, "plugin-src")
	infoFile := filepath.Join(root, "provenance")
	writeTestFile(t, srcA, "deploy-bytes")
	writeTestFile(t, srcB, "plugin-bytes")
	writeTestFile(t, infoFile, "commit=abc123\nbuild_time=2023-11-14T22:13:20Z\n")
	out := filepath.Join(root, "bundle")
	args := []string{
		out,
		infoFile,
		"deploy-linux-arm64", srcA, "0755",
		"mac/RemindersBridge.app/Contents/Info.plist", srcB, "0644",
	}
	if err := runAssemble(args); err != nil {
		t.Fatalf("runAssemble: %v", err)
	}
	data, err := os.ReadFile(filepath.Join(out, "deploy-linux-arm64"))
	if err != nil {
		t.Fatal(err)
	}
	if string(data) != "deploy-bytes" {
		t.Fatalf("deploy bytes = %q", string(data))
	}
	info, err := os.ReadFile(filepath.Join(out, "BUILD-INFO"))
	if err != nil {
		t.Fatal(err)
	}
	text := string(info)
	if !strings.Contains(text, "commit=abc123\nbuild_time=2023-11-14T22:13:20Z\n") {
		t.Fatalf("BUILD-INFO missing provenance: %q", text)
	}
	sumA := sha256.Sum256([]byte("deploy-bytes"))
	sumB := sha256.Sum256([]byte("plugin-bytes"))
	want := "sha256 deploy-linux-arm64 " + hex.EncodeToString(sumA[:]) + "\nsha256 mac/RemindersBridge.app/Contents/Info.plist " + hex.EncodeToString(sumB[:]) + "\n"
	if !strings.HasSuffix(text, want) {
		t.Fatalf("BUILD-INFO hashes = %q, want suffix %q", text, want)
	}
}

func TestAssembleRejectsEscapingDestination(t *testing.T) {
	root := t.TempDir()
	src := filepath.Join(root, "src")
	info := filepath.Join(root, "info")
	writeTestFile(t, src, "x")
	writeTestFile(t, info, "commit=x\n")
	err := runAssemble([]string{filepath.Join(root, "out"), info, "../escape", src, "0644"})
	if err == nil {
		t.Fatalf("runAssemble accepted escaping destination")
	}
}
