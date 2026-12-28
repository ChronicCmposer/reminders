package main

import (
	"crypto/sha256"
	"encoding/hex"
	"fmt"
	"os"
	"path/filepath"
	"sort"
	"strconv"
	"strings"
)

func runAssemble(args []string) error {
	if len(args) < 2 || (len(args)-2)%3 != 0 {
		return fmt.Errorf("usage: assemble <output-dir> <build-info> <dest> <src> <mode> [...]")
	}
	outputDir := args[0]
	buildInfoPath := args[1]
	if err := os.MkdirAll(outputDir, 0o755); err != nil {
		return fmt.Errorf("create output directory %s: %w", outputDir, err)
	}

	digests := make(map[string]string)
	for index := 2; index < len(args); index += 3 {
		dest := args[index]
		src := args[index+1]
		modeText := args[index+2]
		cleanDest, err := cleanDestination(dest)
		if err != nil {
			return err
		}
		mode, err := strconv.ParseUint(modeText, 8, 32)
		if err != nil {
			return fmt.Errorf("parse mode %q for %s: %w", modeText, cleanDest, err)
		}
		data, err := os.ReadFile(src)
		if err != nil {
			return fmt.Errorf("read %s: %w", src, err)
		}
		target := filepath.Join(outputDir, filepath.FromSlash(cleanDest))
		if err := os.MkdirAll(filepath.Dir(target), 0o755); err != nil {
			return fmt.Errorf("create directory for %s: %w", cleanDest, err)
		}
		fileMode := os.FileMode(mode)
		if err := os.WriteFile(target, data, fileMode); err != nil {
			return fmt.Errorf("write %s: %w", cleanDest, err)
		}
		if err := os.Chmod(target, fileMode); err != nil {
			return fmt.Errorf("chmod %s: %w", cleanDest, err)
		}
		sum := sha256.Sum256(data)
		digests[cleanDest] = hex.EncodeToString(sum[:])
	}

	info, err := os.ReadFile(buildInfoPath)
	if err != nil {
		return fmt.Errorf("read build info %s: %w", buildInfoPath, err)
	}
	var builder strings.Builder
	trimmed := strings.TrimRight(string(info), "\n")
	if trimmed != "" {
		builder.WriteString(trimmed)
		builder.WriteByte('\n')
	}
	members := make([]string, 0, len(digests))
	for member := range digests {
		members = append(members, member)
	}
	sort.Strings(members)
	for _, member := range members {
		fmt.Fprintf(&builder, "sha256 %s %s\n", member, digests[member])
	}
	if err := os.WriteFile(filepath.Join(outputDir, "BUILD-INFO"), []byte(builder.String()), 0o644); err != nil {
		return fmt.Errorf("write BUILD-INFO: %w", err)
	}
	return nil
}

func cleanDestination(dest string) (string, error) {
	if dest == "" || filepath.IsAbs(dest) || strings.HasPrefix(dest, "/") {
		return "", fmt.Errorf("destination %q must be a relative path", dest)
	}
	clean := filepath.ToSlash(filepath.Clean(dest))
	if clean == "." || clean == ".." || strings.HasPrefix(clean, "../") {
		return "", fmt.Errorf("destination %q escapes the bundle", dest)
	}
	return clean, nil
}
