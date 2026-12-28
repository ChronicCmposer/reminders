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

const defaultStagingDir = "/root/Downloads/reminders-bridge"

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

func runStage(args []string) error {
	destination := defaultStagingDir
	if len(args) == 1 {
		destination = args[0]
	} else if len(args) > 1 {
		return fmt.Errorf("usage: stage [destination]")
	}
	source, err := locateReleaseBundle()
	if err != nil {
		return err
	}
	return stageTree(source, destination)
}

func stageTree(source, destination string) error {
	info, err := os.Stat(source)
	if err != nil {
		return fmt.Errorf("stat release bundle %s: %w", source, err)
	}
	if !info.IsDir() {
		return fmt.Errorf("release bundle %s is not a directory", source)
	}
	if info, err := os.Stat(filepath.Join(source, "BUILD-INFO")); err != nil || !info.Mode().IsRegular() {
		return fmt.Errorf("release bundle %s has no regular BUILD-INFO", source)
	}
	cleanDestination := filepath.Clean(destination)
	if cleanDestination == string(filepath.Separator) || cleanDestination == "." {
		return fmt.Errorf("refusing to stage into %s", destination)
	}
	parent := filepath.Dir(cleanDestination)
	if err := os.MkdirAll(parent, 0o755); err != nil {
		return fmt.Errorf("create staging parent %s: %w", parent, err)
	}
	temp, err := os.MkdirTemp(parent, ".reminders-bridge-stage-")
	if err != nil {
		return fmt.Errorf("create staging directory: %w", err)
	}
	cleanup := true
	defer func() {
		if cleanup {
			os.RemoveAll(temp)
		}
	}()
	if err := copyTree(source, temp, ""); err != nil {
		return err
	}
	if err := os.Chmod(temp, 0o755); err != nil {
		return fmt.Errorf("chmod staging directory: %w", err)
	}
	if err := os.RemoveAll(cleanDestination); err != nil {
		return fmt.Errorf("remove old staging directory %s: %w", cleanDestination, err)
	}
	if err := os.Rename(temp, cleanDestination); err != nil {
		return fmt.Errorf("move staging directory into %s: %w", cleanDestination, err)
	}
	cleanup = false
	return nil
}

func copyTree(source, destination, relative string) error {
	entries, err := os.ReadDir(source)
	if err != nil {
		return fmt.Errorf("read directory %s: %w", source, err)
	}
	for _, entry := range entries {
		sourcePath := filepath.Join(source, entry.Name())
		destinationPath := filepath.Join(destination, entry.Name())
		childRelative := entry.Name()
		if relative != "" {
			childRelative = filepath.Join(relative, entry.Name())
		}
		info, err := entry.Info()
		if err != nil {
			return fmt.Errorf("inspect %s: %w", sourcePath, err)
		}
		switch {
		case info.IsDir():
			if err := os.MkdirAll(destinationPath, 0o755); err != nil {
				return fmt.Errorf("create directory %s: %w", destinationPath, err)
			}
			if err := copyTree(sourcePath, destinationPath, childRelative); err != nil {
				return err
			}
			if err := os.Chmod(destinationPath, 0o755); err != nil {
				return fmt.Errorf("chmod directory %s: %w", destinationPath, err)
			}
		case info.Mode().IsRegular():
			data, err := os.ReadFile(sourcePath)
			if err != nil {
				return fmt.Errorf("read %s: %w", sourcePath, err)
			}
			mode := stagedFileMode(filepath.ToSlash(childRelative), info.Mode().Perm())
			if err := os.WriteFile(destinationPath, data, mode); err != nil {
				return fmt.Errorf("write %s: %w", destinationPath, err)
			}
			if err := os.Chmod(destinationPath, mode); err != nil {
				return fmt.Errorf("chmod %s: %w", destinationPath, err)
			}
		default:
			return fmt.Errorf("unsupported file type in release bundle: %s", sourcePath)
		}
	}
	return nil
}

func stagedFileMode(relative string, sourceMode os.FileMode) os.FileMode {
	switch {
	case strings.HasPrefix(relative, "deploy-"):
		return 0o755
	case relative == "linux/bin/reminders-mcp":
		return 0o755
	case relative == "mac/RemindersBridge.app/Contents/MacOS/reminders-bridge":
		return 0o755
	case strings.HasPrefix(relative, "mac/RemindersBridge.app/Contents/Frameworks/") && strings.HasSuffix(relative, ".dylib"):
		return 0o755
	case relative == "BUILD-INFO",
		relative == "mac/config.json",
		relative == "mac/cc.cmposer.reminders-bridge.plist",
		relative == "linux/plugin/reminders-bridge/index.ts",
		relative == "mac/RemindersBridge.app/Contents/Info.plist":
		return 0o644
	default:
		return sourceMode & 0o777
	}
}

func locateReleaseBundle() (string, error) {
	if env := os.Getenv("RELEASE_BUNDLE_DIR"); env != "" {
		if isDirectory(env) {
			return env, nil
		}
		return "", fmt.Errorf("RELEASE_BUNDLE_DIR %s is not a directory", env)
	}
	var candidates []string
	addBase := func(base string) {
		for _, workspace := range []string{"_main", "reminders"} {
			candidates = append(candidates, filepath.Join(base, workspace, "release_bundle"))
		}
		candidates = append(candidates, filepath.Join(base, "release_bundle"))
	}
	if runfiles := os.Getenv("RUNFILES_DIR"); runfiles != "" {
		addBase(runfiles)
	}
	if executable, err := os.Executable(); err == nil {
		addBase(executable + ".runfiles")
	}
	if manifest := os.Getenv("RUNFILES_MANIFEST_FILE"); manifest != "" {
		if roots, err := releaseBundleRootsFromManifest(manifest); err == nil {
			candidates = append(candidates, roots...)
		}
	}
	if workspace := os.Getenv("BUILD_WORKSPACE_DIRECTORY"); workspace != "" {
		candidates = append(candidates, filepath.Join(workspace, "bazel-bin", "release_bundle"))
	}
	if cwd, err := os.Getwd(); err == nil {
		candidates = append(candidates, filepath.Join(cwd, "bazel-bin", "release_bundle"))
	}
	for _, candidate := range candidates {
		if isDirectory(candidate) {
			return candidate, nil
		}
	}
	return "", fmt.Errorf("cannot locate release_bundle tree")
}

func releaseBundleRootsFromManifest(path string) ([]string, error) {
	data, err := os.ReadFile(path)
	if err != nil {
		return nil, err
	}
	var roots []string
	for _, line := range strings.Split(string(data), "\n") {
		if line == "" {
			continue
		}
		index := strings.Index(line, " ")
		if index < 0 {
			continue
		}
		key := line[:index]
		value := line[index+1:]
		for _, prefix := range []string{"_main/release_bundle", "reminders/release_bundle"} {
			if key == prefix {
				roots = append(roots, value)
				continue
			}
			if strings.HasPrefix(key, prefix+"/") {
				relative := strings.TrimPrefix(key, prefix+"/")
				suffix := filepath.FromSlash(relative)
				if strings.HasSuffix(value, suffix) {
					root := strings.TrimSuffix(value, suffix)
					root = strings.TrimSuffix(root, string(filepath.Separator))
					if root != "" {
						roots = append(roots, root)
					}
				}
			}
		}
	}
	return roots, nil
}

func isDirectory(path string) bool {
	info, err := os.Stat(path)
	return err == nil && info.IsDir()
}
