package main

import "testing"

func TestParseLauncherArgsAcceptsLoaderLibsAndCommand(t *testing.T) {
	parsed, err := parseLauncherArgs([]string{"--loader", "/ld.so", "--lib", "/a", "--lib", "/b", "--", "/bin/tool", "-x"})
	if err != nil {
		t.Fatal(err)
	}
	if parsed.loader != "/ld.so" || len(parsed.libDirs) != 2 || parsed.binary != "/bin/tool" || len(parsed.args) != 1 || parsed.args[0] != "-x" {
		t.Fatalf("unexpected parse result: %+v", parsed)
	}
}

func TestParseLauncherArgsRejectsMissingSeparator(t *testing.T) {
	if _, err := parseLauncherArgs([]string{"--loader", "/ld.so", "/bin/tool"}); err == nil {
		t.Fatal("expected error for missing --")
	}
}

func TestParseLauncherArgsRejectsMissingLoader(t *testing.T) {
	if _, err := parseLauncherArgs([]string{"--", "/bin/tool"}); err == nil {
		t.Fatal("expected error for missing --loader")
	}
}
