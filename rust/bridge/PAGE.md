# Page handles

Include loom_page.h. Open the compiled document and keep the returned id for the window. Trust codes 0, 1 and 2 select untrusted, user and bundled app documents. The host chooses the trust level and grants library access. Use loom_page_frame to read the opening frame. Each loom_page_step applies the event batch in order, scrolls and returns the resulting frame. Copy a frame with loom_bridge_read and release its id with loom_bridge_free. Release the page id when the window closes. A successful step with id and length zero reuses the preceding frame. A malformed command packet returns REFUSED before the turn. A failed running turn retires the page.

## Input

The four-byte magic LPI1 precedes one value. Integers, doubles, lengths and fixed fields use little endian. Each value starts with one byte. Tags 0, 1 and 2 are null, false and true. Tag 3 has a signed 64-bit integer, 4 a binary64 number, 5 a UTF-8 string preceded by its u32 byte length, 6 a u32 count and that many values, and 7 a u32 count and that many pairs of a length-prefixed UTF-8 key and a value. The packet limit is 16 MiB, 262,144 nodes, 64 levels and 1 MiB per string.

An opening packet is the list [surface, measurements, bindings, slots]. The surface fields in order are viewport width, height, time in seconds, scale factor, backing scale, flags, row-keep multiplier or null, and resource revision. Flag bits 1, 2, 4 and 8 select dark, right-to-left, reduced motion and accessibility. A binding is [name, kind, minimumTrust, minimumArity, maximumArity]. Kinds 0 through 3 mean pure, action, source and async. A slot is [compiledSlotIndex, initialValue].

Measurements come from the host in one batch. A text entry is [0, instance, text, lineLimit, offeredWidth, measuredWidth, measuredHeight, reusable]. An image entry is [1, name, width, height]. Missing required measurements refuse the frame. Advance the resource revision when resource measurements change.

A step packet is [surface, measurements, events, scrolls]. Each scroll is [instance, distance]. Event lists are [0, slot, newValue], [1, handlerName, arguments], [2, time], [3, instance, property, arguments], [4, slot, generation, sourceValue], [5, request, branch, success, replyValue] or [6, instance, fromRow, toRow]. An idle tick accepts the four-byte magic LPI0 followed by binary64 time.

## Output

LPF1 precedes u64 session, revision and resource numbers, a byte for ongoing motion, and an optional binary64 next deadline (presence byte first). Then follow the ordered layer array, emitted host effects and accessibility nodes. Arrays start with a u32 count. Each layer carries the instance, persistent identity, kind, frame, clip, opacity, pose, evaluated properties and drawing operations. Rectangles use four binary64 numbers (x, y, width, height). Colors are binary64 RGBA. Vectors refer to the compiled document's picture table. Typed values in properties and host arguments use the input encoding. Output tag 8 contains the span text, a plain-text flag, and runs of UTF-16 location, length and attribute value. The exact field order for the six operations, effects and accessibility entries is in src/page/frame.rs. A frame may be read again. Deliver its effects once for its producing event batch.
