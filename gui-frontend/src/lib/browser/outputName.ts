/**
 * 変換の出力の名前（`X_processed.jpg`・`X_processed_N.jpg`）か。
 *
 * まとめて選ぶときに、変換済みの写真を入れないために使う。規則は Rust の `is_output_name`
 * （`core/src/lib.rs`）と同じで、見本を共有してテストする
 */
export function isOutputName(name: string): boolean {
  return /_processed(?:_[0-9]+)?\.jpg$/.test(name);
}
