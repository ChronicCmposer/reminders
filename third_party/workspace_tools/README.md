# workspace_tools

Pins the precompiled workspace-tools v0.1.3 archives used for Bazel workspace
status values.

Archives:

- arm64: https://github.com/ChronicCmposer/workspace-tools/releases/download/v0.1.3/workspace-tools-linux-arm64-v0.1.3.tar.gz
  SHA-256: `8e4bdadbea716ef925d8017280a298c76afa57609dddd4832e7c49b87626d80e`
- amd64: https://github.com/ChronicCmposer/workspace-tools/releases/download/v0.1.3/workspace-tools-linux-amd64-v0.1.3.tar.gz
  SHA-256: `92bd2baecabb5cb94a11144dc53e0d18ac12be65fbc0dd604bddc5c02eb71cb2`

Targets:

- `//third_party/workspace_tools:workspace_status`
- `//third_party/workspace_tools:publish`
- `//third_party/workspace_tools:bump_version`
