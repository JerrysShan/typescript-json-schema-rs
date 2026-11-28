export interface Tree<T> {
    value: T
    children?: Tree<T>[]
}
export interface Person {
    /** Display name.
     * @minLength 2
     */
    name: string
}
export type Page<T> = { rows: T[], next: string | null }
