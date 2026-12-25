import { expect, test } from "bun:test";
import sample from "../../../../core/tests/fixtures/output_names.json";
import { isOutputName } from "./outputName";

// 見本は Rust のテスト（core/src/lib.rs の output_names_are_recognised）と同じもの
test("変換の出力の名前だけを見分ける", () => {
  expect(sample.output.filter((name) => !isOutputName(name))).toEqual([]);
  expect(sample.not_output.filter(isOutputName)).toEqual([]);
});
