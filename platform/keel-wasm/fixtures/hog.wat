;; EXT-001 fixture: hog — a guest that outgrows its linear-memory cap.
;;
;; The metering legs divide by what stops the guest: fuel stops work, the epoch
;; deadline stops time, and `StoreLimits`/`SandboxLimits` stops *space*. Only the
;; third leg had no fixture, so nothing in the tree proved what a guest sees when
;; the host refuses a growth: wasmtime may trap the `memory.grow` instruction
;; (the call fails with the limiter's error) or answer it with the wasm-defined
;; failure value `-1` (the guest survives and must cope). The loop records both:
;;
;;  * if growth is refused by VALUE, the guest counts the attempts it made and
;;    returns "grow-refused-by-value" — an ordinary 200 whose body says the cap
;;    was reached without a trap;
;;  * if growth is refused by TRAP, `kelson_call` never returns and the host
;;    classifies the failure.
;;
;; Which of the two happens is asserted by the metering suite, not assumed here.
(module
  (memory (export "memory") 1)
  (global $heap (mut i32) (i32.const 4096))

  (data (i32.const 1024)
    "{\"module\":{\"name\":\"hog\",\"version\":\"0.1.0\",\"api\":1},\"capabilities\":{\"hog\":{\"profile\":\"READ\"}}}\00")
  (data (i32.const 2048) "grow-refused-by-value")                         ;; 21 bytes

  ;; The host allocates the op and input buffers through this export before it
  ;; calls `kelson_call`, so a guest that answered 0 here would be refused
  ;; ("kelson_alloc returned null") before the growth loop ever ran, and the
  ;; probe would measure the wrong refusal. A plain bump allocator above the
  ;; static data keeps the fixture pointed at the memory cap.
  (func (export "kelson_alloc") (param $n i32) (result i32)
    (local $p i32)
    (local.set $p (global.get $heap))
    (global.set $heap
      (i32.add (local.get $p)
               (i32.and (i32.add (local.get $n) (i32.const 7)) (i32.const -8))))
    (if (i32.gt_u (global.get $heap) (i32.const 65536))
      (then
        (global.set $heap (local.get $p))
        (return (i32.const 0))))
    (local.get $p))

  (func (export "kelson_manifest") (result i64)
    (local $p i32)
    (local.set $p (i32.const 1024))
    (block $done
      (loop $scan
        (br_if $done (i32.eqz (i32.load8_u (local.get $p))))
        (local.set $p (i32.add (local.get $p) (i32.const 1)))
        (br $scan)))
    (i64.or
      (i64.shl (i64.extend_i32_u (i32.const 1024)) (i64.const 32))
      (i64.extend_i32_u (i32.sub (local.get $p) (i32.const 1024)))))

  (func (export "kelson_call")
        (param $op i32) (param $op_len i32) (param $in i32) (param $in_len i32)
        (result i64)
    (local $tries i32)
    (local $prev i32)
    (block $done
      (loop $l
        ;; Bounded on purpose: a by-value refusal must not become the fuel leg's
        ;; infinite loop, or the test would prove the wrong meter.
        (br_if $done (i32.ge_u (local.get $tries) (i32.const 4096)))
        (local.set $prev (memory.grow (i32.const 16)))
        (br_if $done (i32.eq (local.get $prev) (i32.const -1)))
        (local.set $tries (i32.add (local.get $tries) (i32.const 1)))
        (br $l)))
    (i64.or
      (i64.shl (i64.extend_i32_u (i32.const 2048)) (i64.const 32))
      (i64.extend_i32_u (i32.const 21)))))
