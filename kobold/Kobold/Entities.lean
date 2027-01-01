/-! Names for characters in HTML, of which XML has only five. -/

namespace Entities

/-- Those from 160 to 255, in order. -/
private def latin : String := "nbsp iexcl cent pound curren yen brvbar sect uml copy ordf laquo not shy reg macr " ++
  "deg plusmn sup2 sup3 acute micro para middot cedil sup1 ordm raquo frac14 frac12 frac34 iquest " ++
  "Agrave Aacute Acirc Atilde Auml Aring AElig Ccedil Egrave Eacute Ecirc Euml Igrave Iacute Icirc Iuml " ++
  "ETH Ntilde Ograve Oacute Ocirc Otilde Ouml times Oslash Ugrave Uacute Ucirc Uuml Yacute THORN szlig " ++
  "agrave aacute acirc atilde auml aring aelig ccedil egrave eacute ecirc euml igrave iacute icirc iuml " ++
  "eth ntilde ograve oacute ocirc otilde ouml divide oslash ugrave uacute ucirc uuml yacute thorn yuml"

/-- Each after its character. -/
private def others : String := "&amp <lt >gt \"quot 'apos ŒOElig œoelig ŠScaron šscaron ŸYuml ƒfnof ˆcirc ˜tilde " ++
  "\u2002ensp \u2003emsp \u2009thinsp \u200czwnj \u200dzwj \u200elrm \u200frlm " ++
  "–ndash —mdash ‘lsquo ’rsquo ‚sbquo “ldquo ”rdquo „bdquo †dagger ‡Dagger •bull …hellip ‰permil " ++
  "′prime ″Prime ‹lsaquo ›rsaquo ‾oline ⁄frasl €euro ℑimage ℘weierp ℜreal ™trade ℵalefsym " ++
  "←larr ↑uarr →rarr ↓darr ↔harr ↵crarr ⇐lArr ⇑uArr ⇒rArr ⇓dArr ⇔hArr ∀forall ∂part ∃exist ∅empty " ++
  "∇nabla ∈isin ∉notin ∋ni ∏prod ∑sum −minus ∗lowast √radic ∝prop ∞infin ∠ang ∧and ∨or ∩cap ∪cup " ++
  "∫int ∴there4 ∼sim ≅cong ≈asymp ≠ne ≡equiv ≤le ≥ge ⊂sub ⊃sup ⊄nsub ⊆sube ⊇supe ⊕oplus ⊗otimes " ++
  "⊥perp ⋅sdot ⌈lceil ⌉rceil ⌊lfloor ⌋rfloor ⟨lang ⟩rang ◊loz ♠spades ♣clubs ♥hearts ♦diams " ++
  "ΑAlpha ΒBeta ΓGamma ΔDelta ΕEpsilon ΖZeta ΗEta ΘTheta ΙIota ΚKappa ΛLambda ΜMu ΝNu ΞXi ΟOmicron " ++
  "ΠPi ΡRho ΣSigma ΤTau ΥUpsilon ΦPhi ΧChi ΨPsi ΩOmega αalpha βbeta γgamma δdelta εepsilon ζzeta " ++
  "ηeta θtheta ιiota κkappa λlambda μmu νnu ξxi οomicron πpi ρrho ςsigmaf σsigma τtau υupsilon φphi " ++
  "χchi ψpsi ωomega ϑthetasym ϒupsih ϖpiv"

def names : List (String × Char) :=
  (latin.splitOn " ").zipIdx.map (fun (n, i) => (n, Char.ofNat (160 + i))) ++
  (others.splitOn " ").filterMap fun e => match e.toList with
    | c :: name => some (String.ofList name, c)
    | [] => none

/-- What Windows has from 128 to 159, where others have nothing that can be seen. -/
private def windows : Array Char := #[
  '€', '\u0081', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u008d', 'Ž', '\u008f',
  '\u0090', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u009d', 'ž', 'Ÿ']

def windows1252 (code : Nat) : Char :=
  if code < 128 then Char.ofNat code else windows.getD (code - 128) (Char.ofNat code)

private def number (digits : List Char) : Option Nat := do
  let (base, digits) := match digits with
    | 'x' :: r | 'X' :: r => (16, r)
    | _ => (10, digits)
  guard (!digits.isEmpty && digits.length ≤ 8)
  digits.foldlM (init := 0) fun v c => do
    let d ← if c.isDigit then some (c.toNat - 48)
      else if 'a' ≤ c.toLower ∧ c.toLower ≤ 'f' then some (c.toLower.toNat - 87) else none
    guard (d < base)
    return v * base + d

private def one (name : List Char) : Option Char :=
  match name with
  | '#' :: digits => do
    let n ← number digits
    guard (n.isValidChar && n != 0)
    -- Books from Windows mean its characters by these.
    return if n < 256 then windows1252 n else Char.ofNat n
  | _ => names.lookup (String.ofList name)

/-- Puts characters in place of their names. What is not a name stays. -/
def decode (s : String) : String :=
  if s.contains '&' then
    let (out, pending) := s.foldl (init := ("", none)) fun (out, pending) c =>
      match pending with
      | none => if c == '&' then (out, some []) else (out.push c, none)
      | some name =>
        if c == ';' then
          match one name.reverse with
          | some found => (out.push found, none)
          | none => (give out name |>.push ';', none)
        else if c == '&' then (give out name, some [])
        else if name.length ≥ 12 then (give out name |>.push c, none)
        else (out, some (c :: name))
    match pending with
    | some name => give out name
    | none => out
  else s
where
  give (out : String) (name : List Char) : String := name.foldr (fun c s => s.push c) (out.push '&')

/-- Whether XML allows a character. -/
def allowed (c : Char) : Bool := c ≥ ' ' && c != '\ufffe' && c != '\uffff' || c == '\n' || c == '\t'

/-- For text and attributes in XML. -/
def escape (s : String) (out : String := "") : String :=
  s.foldl (init := out) fun out c => match c with
    | '&' => out ++ "&amp;"
    | '<' => out ++ "&lt;"
    | '>' => out ++ "&gt;"
    | '"' => out ++ "&quot;"
    | '\r' => out.push '\n'
    | c => if allowed c then out.push c else out

end Entities
