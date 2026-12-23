// What the tests of a plugin have as `node:test` and as `node:assert/strict`.

declare module "node:test" {
    /** Adds a test. It fails when `does` throws, or ends in an error. */
    export function test(name: string, does: () => void | Promise<void>): void;
    /** Adds the tests that `adds` adds, under a `name` that they have in common. */
    export function describe(name: string, adds: () => void): void;
    export { test as it, test as default };
}

declare module "node:assert/strict" {
    type Fits = RegExp | object | ((error: any) => boolean);

    interface Assert {
        (value: unknown, message?: string): asserts value;
        ok(value: unknown, message?: string): asserts value;
        equal<T>(actual: unknown, expected: T, message?: string): asserts actual is T;
        notEqual(actual: unknown, expected: unknown, message?: string): void;
        deepEqual<T>(actual: unknown, expected: T, message?: string): asserts actual is T;
        notDeepEqual(actual: unknown, expected: unknown, message?: string): void;
        match(text: string, pattern: RegExp, message?: string): void;
        doesNotMatch(text: string, pattern: RegExp, message?: string): void;
        throws(does: () => unknown, error?: Fits, message?: string): void;
        doesNotThrow(does: () => unknown, message?: string): void;
        rejects(does: Promise<unknown> | (() => Promise<unknown>), error?: Fits, message?: string): Promise<void>;
        doesNotReject(does: Promise<unknown> | (() => Promise<unknown>), message?: string): Promise<void>;
        fail(message?: string): never;
    }
    const assert: Assert;
    export default assert;
}

declare module "node:assert" {
    export { default } from "node:assert/strict";
}
