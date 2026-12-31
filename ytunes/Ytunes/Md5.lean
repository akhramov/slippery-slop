/-! MD5, which Last.fm wants its requests signed with. -/

namespace Md5

private def shifts : Array UInt32 := #[7, 12, 17, 22, 5, 9, 14, 20, 4, 11, 16, 23, 6, 10, 15, 21]
private def table : Array UInt32 := (Array.range 64).map fun i => ((i + 1).toFloat.sin.abs * 4294967296).toUInt64.toUInt32

def hash (m : ByteArray) : ByteArray := Id.run do
  let mut b := m.push 0x80
  while b.size % 64 != 56 do b := b.push 0
  for i in [0:8] do b := b.push ((m.size * 8) >>> (8 * i)).toUInt8
  let mut s : UInt32 × UInt32 × UInt32 × UInt32 := (0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476)
  for k in [0:b.size / 64] do
    let (a0, b0, c0, d0) := s
    let mut (x, y, z, w) := s
    for i in [0:64] do
      let (f, g) := match i / 16 with
        | 0 => ((y &&& z) ||| (~~~y &&& w), i)
        | 1 => ((w &&& y) ||| (~~~w &&& z), (5 * i + 1) % 16)
        | 2 => (y ^^^ z ^^^ w, (3 * i + 5) % 16)
        | _ => (z ^^^ (y ||| ~~~w), 7 * i % 16)
      let o := 64 * k + 4 * g
      let v := (b.get! o).toUInt32 ||| (b.get! (o + 1)).toUInt32 <<< 8 ||| (b.get! (o + 2)).toUInt32 <<< 16 ||| (b.get! (o + 3)).toUInt32 <<< 24
      let t := x + f + table[i]! + v
      let n := shifts[4 * (i / 16) + i % 4]!
      (x, y, z, w) := (w, y + ((t <<< n) ||| (t >>> (32 - n))), y, z)
    s := (a0 + x, b0 + y, c0 + z, d0 + w)
  let mut out := ByteArray.empty
  for v in [s.1, s.2.1, s.2.2.1, s.2.2.2] do
    for n in [0, 8, 16, 24] do out := out.push (v >>> n).toUInt8
  return out

end Md5
