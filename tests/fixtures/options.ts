export namespace Contract {
    export class Model {
        /** 标签 🦀 */
        name = '例子'
        private version = 1
        values = [1, 2]
        /** @ignore */
        callback?: () => void
    }
}
