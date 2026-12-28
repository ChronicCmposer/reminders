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

func TestStageTreeReplacesDestination(t *testing.T) {
	root := t.TempDir()
	source := filepath.Join(root, "source")
	writeTestFile(t, filepath.Join(source, "BUILD-INFO"), "commit=x\n")
	writeTestFile(t, filepath.Join(source, "mac", "config.json"), "{}\n")
	if err := os.Chmod(filepath.Join(source, "mac", "config.json"), 0o755); err != nil {
		t.Fatal(err)
	}
	destination := filepath.Join(root, "destination")
	writeTestFile(t, filepath.Join(destination, "stale"), "old")
	if err := stageTree(source, destination); err != nil {
		t.Fatalf("stageTree: %v", err)
	}
	if _, err := os.Stat(filepath.Join(destination, "stale")); !os.IsNotExist(err) {
		t.Fatalf("stale file still present: %v", err)
	}
	if _, err := os.Stat(filepath.Join(destination, "mac", "config.json")); err != nil {
		t.Fatalf("staged file missing: %v", err)
	}
	info, err := os.Stat(filepath.Join(destination, "mac", "config.json"))
	if err != nil {
		t.Fatal(err)
	}
	if info.Mode().Perm() != 0o644 {
		t.Fatalf("staged mode = %o, want 0644", info.Mode().Perm())
	}
}

func TestStageTreeCopiesReadOnlyBazelTreeWithCanonicalModes(t *testing.T) {
	root := t.TempDir()
	source := filepath.Join(root, "source")
	writeTestFile(t, filepath.Join(source, "linux", "bin", "reminders-mcp"), "binary")
	writeTestFile(t, filepath.Join(source, "mac", "config.json"), "{}\n")
	writeTestFile(t, filepath.Join(source, "BUILD-INFO"), "commit=x\n")
	files := []string{
		filepath.Join(source, "linux", "bin", "reminders-mcp"),
		filepath.Join(source, "mac", "config.json"),
		filepath.Join(source, "BUILD-INFO"),
	}
	for _, path := range files {
		if err := os.Chmod(path, 0o444); err != nil {
			t.Fatal(err)
		}
	}
	directories := []string{
		filepath.Join(source, "mac"),
		filepath.Join(source, "linux", "bin"),
		filepath.Join(source, "linux"),
		source,
	}
	for _, path := range directories {
		if err := os.Chmod(path, 0o555); err != nil {
			t.Fatal(err)
		}
	}
	t.Cleanup(func() {
		for _, path := range directories {
			os.Chmod(path, 0o755)
		}
	})
	destination := filepath.Join(root, "destination")
	if err := stageTree(source, destination); err != nil {
		t.Fatalf("stageTree: %v", err)
	}
	binaryInfo, err := os.Stat(filepath.Join(destination, "linux", "bin", "reminders-mcp"))
	if err != nil {
		t.Fatal(err)
	}
	if binaryInfo.Mode().Perm() != 0o755 {
		t.Fatalf("staged binary mode = %o, want 0755", binaryInfo.Mode().Perm())
	}
	configInfo, err := os.Stat(filepath.Join(destination, "mac", "config.json"))
	if err != nil {
		t.Fatal(err)
	}
	if configInfo.Mode().Perm() != 0o644 {
		t.Fatalf("staged config mode = %o, want 0644", configInfo.Mode().Perm())
	}
	dirInfo, err := os.Stat(filepath.Join(destination, "linux", "bin"))
	if err != nil {
		t.Fatal(err)
	}
	if dirInfo.Mode().Perm() != 0o755 {
		t.Fatalf("staged directory mode = %o, want 0755", dirInfo.Mode().Perm())
	}
}
