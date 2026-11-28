import type { Page, Person, Tree } from "./models"

function lookup() { return { found: true as const } }

export interface Response {
    data: Page<Person>
    tree: Tree<string>
    lookup: ReturnType<typeof lookup>
    event: { kind: "ok", count: number } | { kind: "error", reason: string }
    tuple: [string, number?]
    metrics: Record<string, number>
    status?: "pending" | "ready"
}
