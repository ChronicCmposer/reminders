export default {
  id: "reminders-bridge",
  async setup(ctx) {
    await ctx.mcp.transform((editor) => {
      editor.set("reminders", {
        type: "local",
        command: ["/data/reminders-bridge/bin/reminders-mcp"],
        environment: {
          REMINDERS_BRIDGE_CA: "/data/reminders-bridge/ca.crt",
          REMINDERS_BRIDGE_CERT: "/data/reminders-bridge/client.crt",
          REMINDERS_BRIDGE_KEY: "/data/reminders-bridge/client.key",
        },
        pool: true,
      })
    })
  },
}
