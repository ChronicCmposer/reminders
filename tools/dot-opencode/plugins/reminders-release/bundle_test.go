package main

import (
	"bytes"
	"os"
	"testing"
)

func TestPluginBundleExternals(t *testing.T) {
	args := positionalArgs()
	if len(args) != 1 {
		t.Fatalf("expected plugin bundle, got %v", args)
	}
	bundled, err := os.ReadFile(resolveInput(t, args[0]))
	if err != nil {
		t.Fatalf("read bundle: %v", err)
	}
	for _, needle := range [][]byte{
		[]byte("from \"@opencode/plugin/effect\""),
		[]byte("from \"effect\""),
		[]byte("reminders_commit"),
		[]byte("reminders_bump_patch"),
		[]byte("reminders_release_build"),
		[]byte("reminders_release_publish"),
		[]byte("//:reminders_bridge_arm64_deployment"),
	} {
		if !bytes.Contains(bundled, needle) {
			t.Fatalf("bundle missing %q", needle)
		}
	}
	if bytes.Contains(bundled, []byte("node_modules/@opencode/plugin")) {
		t.Fatalf("bundle inlined @opencode/plugin")
	}
}
