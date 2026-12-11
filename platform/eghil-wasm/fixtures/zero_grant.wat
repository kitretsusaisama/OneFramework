;; ADR 0033 §4 fixture: zero_grant — imports EVERY one of the eleven `host`
;; functions while its sidecar declares no capability at all.
;;
;; Its whole purpose is the deny matrix's whole-module leg: under the grant
;; derived from `zero_grant.module.toml` (empty), the serving linker defines
;; none of these imports, so the module cannot even be linked — the row's
;; literal wording, "zero-grant instantiation denies every host call".
;;
;; It still exports the full ABI-v1 surface so the SCAN link (the full
;; linker) can instantiate it and read `kelson_manifest()`; the refusal has
;; to come from the grant, not from a missing export.
(module
  (import "host" "log" (func $log (param i32 i32)))
  (import "host" "capability_check" (func $capability_check (param i32 i32 i32 i32) (result i32)))
  (import "host" "capability_write" (func $capability_write (param i32 i32 i32 i32) (result i32)))
  (import "host" "capability_audit" (func $capability_audit (param i32 i32 i32 i32) (result i32)))
  (import "host" "model_read" (func $model_read (param i32 i32 i32 i32) (result i64)))
  (import "host" "model_write" (func $model_write (param i32 i32 i32 i32) (result i64)))
  (import "host" "token_read" (func $token_read (param i32 i32 i32 i32) (result i64)))
  (import "host" "token_write" (func $token_write (param i32 i32 i32 i32) (result i64)))
  (import "host" "notify_enqueue" (func $notify_enqueue (param i32 i32) (result i32)))
  (import "host" "password_hash" (func $password_hash (param i32 i32 i32 i32) (result i64)))
  (import "host" "phi" (func $phi (param i32 i32 i32 i32) (result i64)))

  (memory (export "memory") 1)

  ;; Guest manifest — must parse to the same document as the empty sidecar.
  (data (i32.const 1024)
    "{\"module\":{\"name\":\"zero_grant\",\"version\":\"0.1.0\",\"api\":1},\"capabilities\":{}}\00")

  (func $alloc (export "kelson_alloc") (param $n i32) (result i32)
    (i32.const 2048))

  (func (export "kelson_manifest") (result i64)
    (i64.or
      (i64.shl (i64.extend_i32_u (i32.const 1024)) (i64.const 32))
      (i64.extend_i32_u (i32.const 76))))

  ;; Never reached: the serving link refuses to instantiate this module.
  (func (export "kelson_call")
        (param $op i32) (param $op_len i32) (param $in i32) (param $in_len i32)
        (result i64)
    (i64.const 0)))
