// Fido - the journal as Word documents, one per year, so a copy can be kept somewhere else.
// Each document is laid out the way Fido reads Word diaries (a date, a time, then the writing), with the dates and
// times as headings so a screen reader can jump between them. It can be locked with a password, as Word does it.

using System;
using System.Collections.Generic;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Security;
using System.Security.Cryptography;
using System.Text;

namespace Fido
{
    public static class WordExport
    {
        public static List<int> Years(Journal j) { return j.Entries.Select(e => e.When.Year).Distinct().OrderBy(y => y).ToList(); }

        public static string FileName(int year) { return "Fido Journal " + year + ".docx"; }

        /// <summary>The paragraphs for one year: (style, text). Style is "Title", "Heading1", "Heading2" or "" for plain.</summary>
        public static List<KeyValuePair<string, string>> Paragraphs(Journal j, int year, bool withFido)
        {
            var list = new List<KeyValuePair<string, string>>();
            Action<string, string> add = (style, text) => list.Add(new KeyValuePair<string, string>(style, text ?? ""));
            add("Title", "Fido Journal, " + year);
            foreach (var day in j.Entries.Where(e => e.When.Year == year).OrderBy(e => e.When).ThenBy(e => e.Created).GroupBy(e => e.When.Date))
            {
                add("Heading1", DateText.Date(day.Key));
                foreach (var e in day)
                {
                    add("Heading2", DateText.Time(e.When));
                    var details = new List<string>();
                    if (e.DoingText().Length > 0) details.Add(e.DoingText());
                    if (!string.IsNullOrEmpty(e.Feeling)) details.Add("Feeling " + e.Feeling.ToLowerInvariant());
                    if (e.MusicText().Length > 0) details.Add("Listening to " + e.MusicText());
                    if (!string.IsNullOrEmpty(e.Weather)) details.Add("Weather: " + e.Weather);
                    if (e.Tags.Count > 0) details.Add("Tags: " + string.Join(", ", e.Tags));
                    if (details.Count > 0) add("", string.Join(". ", details) + ".");
                    foreach (var line in (e.Text ?? "").Replace("\r\n", "\n").Split('\n')) add("", line);
                    foreach (var id in e.QuoteIds)
                    {
                        var q = j.FindQuote(id);
                        if (q != null) add("", "Quote: \u201C" + q.Text + "\u201D" + (string.IsNullOrWhiteSpace(q.Author) ? "" : ", " + q.Author));
                    }
                    foreach (var a in e.Attachments) add("", "Attachment: " + a.Name + (string.IsNullOrEmpty(a.Seen) ? "" : ". Fido sees: " + a.Seen));
                    if (withFido)
                        foreach (var n in Thoughts.Thread(e)) { add("", Thoughts.Heading(n) + ":"); add("", Thoughts.NoteText(n)); }
                    add("", "");
                }
            }
            return list;
        }

        /// <summary>A Word document (.docx) of these paragraphs.</summary>
        public static byte[] Docx(List<KeyValuePair<string, string>> paragraphs)
        {
            var body = new StringBuilder();
            foreach (var p in paragraphs)
            {
                body.Append("<w:p>");
                if (p.Key.Length > 0) body.Append("<w:pPr><w:pStyle w:val=\"" + p.Key + "\"/></w:pPr>");
                if (p.Value.Length > 0) body.Append("<w:r><w:t xml:space=\"preserve\">" + Xml(p.Value) + "</w:t></w:r>");
                body.Append("</w:p>");
            }
            const string W = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
            var files = new Dictionary<string, string>
            {
                ["[Content_Types].xml"] = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/><Override PartName=\"/word/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml\"/></Types>",
                ["_rels/.rels"] = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/></Relationships>",
                ["word/_rels/document.xml.rels"] = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/></Relationships>",
                ["word/styles.xml"] = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><w:styles xmlns:w=\"" + W + "\">" +
                    "<w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii=\"Calibri\" w:hAnsi=\"Calibri\" w:cs=\"Calibri\"/><w:sz w:val=\"24\"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after=\"120\"/></w:pPr></w:pPrDefault></w:docDefaults>" +
                    "<w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/></w:style>" +
                    "<w:style w:type=\"paragraph\" w:styleId=\"Title\"><w:name w:val=\"Title\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:pPr><w:outlineLvl w:val=\"0\"/></w:pPr><w:rPr><w:sz w:val=\"48\"/></w:rPr></w:style>" +
                    "<w:style w:type=\"paragraph\" w:styleId=\"Heading1\"><w:name w:val=\"heading 1\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:pPr><w:keepNext/><w:spacing w:before=\"360\"/><w:outlineLvl w:val=\"0\"/></w:pPr><w:rPr><w:b/><w:sz w:val=\"32\"/></w:rPr></w:style>" +
                    "<w:style w:type=\"paragraph\" w:styleId=\"Heading2\"><w:name w:val=\"heading 2\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:pPr><w:keepNext/><w:outlineLvl w:val=\"1\"/></w:pPr><w:rPr><w:b/><w:sz w:val=\"26\"/></w:rPr></w:style></w:styles>",
                ["word/document.xml"] = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><w:document xmlns:w=\"" + W + "\"><w:body>" + body + "<w:sectPr><w:pgSz w:w=\"12240\" w:h=\"15840\"/><w:pgMar w:top=\"1440\" w:right=\"1440\" w:bottom=\"1440\" w:left=\"1440\" w:header=\"720\" w:footer=\"720\" w:gutter=\"0\"/></w:sectPr></w:body></w:document>",
            };
            var ms = new MemoryStream();
            using (var zip = new ZipArchive(ms, ZipArchiveMode.Create, true))
                foreach (var f in files)
                    using (var s = zip.CreateEntry(f.Key, CompressionLevel.Optimal).Open())
                    { var b = new UTF8Encoding(false).GetBytes(f.Value); s.Write(b, 0, b.Length); }
            return ms.ToArray();
        }

        /// <summary>Text made safe for Word: no characters XML can't hold.</summary>
        static string Xml(string s)
        {
            var clean = new string((s ?? "").Where(c => c == '\t' || c >= ' ' && c != '\uFFFE' && c != '\uFFFF').ToArray());
            return SecurityElement.Escape(clean);
        }

        /// <summary>One year's document, locked with the password when there is one.</summary>
        public static byte[] Year(Journal j, int year, bool withFido, string password)
        {
            var docx = Docx(Paragraphs(j, year, withFido));
            return string.IsNullOrEmpty(password) ? docx : OfficeLock.Lock(docx, password);
        }
    }

    /// <summary>
    /// Locks a .docx with a password the way Word does (Agile encryption: AES-256 and SHA-512), so Word asks for the
    /// password to open it. Fido's Word importer can open it again with the same password.
    /// </summary>
    public static class OfficeLock
    {
        static readonly byte[] VerifierInputBlock = { 0xfe, 0xa7, 0xd2, 0x76, 0x3b, 0x4b, 0x9e, 0x79 };
        static readonly byte[] VerifierValueBlock = { 0xd7, 0xaa, 0x0f, 0x6d, 0x30, 0x61, 0x34, 0x4e };
        static readonly byte[] KeyValueBlock = { 0x14, 0x6e, 0x0b, 0xe7, 0xab, 0xac, 0xd0, 0xd6 };
        static readonly byte[] HmacKeyBlock = { 0x5f, 0xb2, 0xad, 0x01, 0x0c, 0xb9, 0xe1, 0xf6 };
        static readonly byte[] HmacValueBlock = { 0xa0, 0x67, 0x7f, 0x02, 0xb2, 0x2c, 0x84, 0x33 };
        const int Spin = 100000;

        static byte[] Random(int n) { var b = new byte[n]; using (var r = RandomNumberGenerator.Create()) r.GetBytes(b); return b; }

        static byte[] Sha(params byte[][] parts) { using (var h = SHA512.Create()) return h.ComputeHash(parts.SelectMany(p => p).ToArray()); }

        static byte[] Fit(byte[] b, int len, byte pad) { var r = new byte[len]; for (int i = 0; i < len; i++) r[i] = i < b.Length ? b[i] : pad; return r; }

        static byte[] Encrypt(byte[] key, byte[] iv, byte[] data)
        {
            var padded = Fit(data, (data.Length + 15) / 16 * 16, 0);
            using (var aes = Aes.Create())
            {
                aes.Key = key; aes.IV = iv; aes.Mode = CipherMode.CBC; aes.Padding = PaddingMode.None;
                using (var e = aes.CreateEncryptor()) return e.TransformFinalBlock(padded, 0, padded.Length);
            }
        }

        public static byte[] Lock(byte[] docx, string password)
        {
            byte[] keySalt = Random(16), passSalt = Random(16), secret = Random(32), verifier = Random(16), hmacKey = Random(64);
            // The key that the password makes.
            byte[] hash = Sha(passSalt, Encoding.Unicode.GetBytes(password));
            for (int i = 0; i < Spin; i++) hash = Sha(BitConverter.GetBytes(i), hash);
            Func<byte[], byte[]> keyFor = block => Fit(Sha(hash, block), 32, 0x36);

            // The document, in 4096-byte pieces, after its length.
            var package = new MemoryStream();
            package.Write(BitConverter.GetBytes((long)docx.Length), 0, 8);
            for (int seg = 0, off = 0; off < docx.Length; seg++, off += 4096)
            {
                var piece = new byte[Math.Min(4096, docx.Length - off)];
                Buffer.BlockCopy(docx, off, piece, 0, piece.Length);
                var enc = Encrypt(secret, Fit(Sha(keySalt, BitConverter.GetBytes(seg)), 16, 0x36), piece);
                package.Write(enc, 0, enc.Length);
            }
            var packageBytes = package.ToArray();
            byte[] hmac; using (var h = new HMACSHA512(hmacKey)) hmac = h.ComputeHash(packageBytes);
            var encHmacKey = Encrypt(secret, Fit(Sha(keySalt, HmacKeyBlock), 16, 0x36), hmacKey);
            var encHmacValue = Encrypt(secret, Fit(Sha(keySalt, HmacValueBlock), 16, 0x36), hmac);

            Func<byte[], string> B = Convert.ToBase64String;
            string xml = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n" +
                "<encryption xmlns=\"http://schemas.microsoft.com/office/2006/encryption\" xmlns:p=\"http://schemas.microsoft.com/office/2006/keyEncryptor/password\" xmlns:c=\"http://schemas.microsoft.com/office/2006/keyEncryptor/certificate\">" +
                "<keyData saltSize=\"16\" blockSize=\"16\" keyBits=\"256\" hashSize=\"64\" cipherAlgorithm=\"AES\" cipherChaining=\"ChainingModeCBC\" hashAlgorithm=\"SHA512\" saltValue=\"" + B(keySalt) + "\"/>" +
                "<dataIntegrity encryptedHmacKey=\"" + B(encHmacKey) + "\" encryptedHmacValue=\"" + B(encHmacValue) + "\"/>" +
                "<keyEncryptors><keyEncryptor uri=\"http://schemas.microsoft.com/office/2006/keyEncryptor/password\">" +
                "<p:encryptedKey spinCount=\"" + Spin + "\" saltSize=\"16\" blockSize=\"16\" keyBits=\"256\" hashSize=\"64\" cipherAlgorithm=\"AES\" cipherChaining=\"ChainingModeCBC\" hashAlgorithm=\"SHA512\" saltValue=\"" + B(passSalt) + "\"" +
                " encryptedVerifierHashInput=\"" + B(Encrypt(keyFor(VerifierInputBlock), passSalt, verifier)) + "\"" +
                " encryptedVerifierHashValue=\"" + B(Encrypt(keyFor(VerifierValueBlock), passSalt, Sha(verifier))) + "\"" +
                " encryptedKeyValue=\"" + B(Encrypt(keyFor(KeyValueBlock), passSalt, secret)) + "\"/>" +
                "</keyEncryptor></keyEncryptors></encryption>";
            var info = new MemoryStream();
            info.Write(new byte[] { 4, 0, 4, 0, 0x40, 0, 0, 0 }, 0, 8);
            var x = Encoding.UTF8.GetBytes(xml); info.Write(x, 0, x.Length);

            var cf = new CompoundWriter();
            var ds = cf.Storage(cf.Root, "\u0006DataSpaces");
            cf.Stream(ds, "Version", Hex("3c0000004d006900630072006f0073006f00660074002e0043006f006e007400610069006e00650072002e004400610074006100530070006100630065007300010000000100000001000000"));
            cf.Stream(ds, "DataSpaceMap", Hex("08000000010000006800000001000000000000002000000045006e0063007200790070007400650064005000610063006b00610067006500320000005300740072006f006e00670045006e006300720079007000740069006f006e004400610074006100530070006100630065000000"));
            var info2 = cf.Storage(ds, "DataSpaceInfo");
            cf.Stream(info2, "StrongEncryptionDataSpace", Hex("0800000001000000320000005300740072006f006e00670045006e006300720079007000740069006f006e005400720061006e00730066006f0072006d000000"));
            var ti = cf.Storage(ds, "TransformInfo");
            var tr = cf.Storage(ti, "StrongEncryptionTransform");
            cf.Stream(tr, "\u0006Primary", Hex("58000000010000004c0000007b00460046003900410033004600300033002d0035003600450046002d0034003600310033002d0042004400440035002d003500410034003100430031004400300037003200340036007d004e0000004d006900630072006f0073006f00660074002e0043006f006e007400610069006e00650072002e0045006e006300720079007000740069006f006e005400720061006e00730066006f0072006d00000001000000010000000100000000000000000000000000000004000000"));
            cf.Stream(cf.Root, "EncryptionInfo", info.ToArray());
            cf.Stream(cf.Root, "EncryptedPackage", packageBytes);
            return cf.ToBytes();
        }

        static byte[] Hex(string h) { var b = new byte[h.Length / 2]; for (int i = 0; i < b.Length; i++) b[i] = Convert.ToByte(h.Substring(i * 2, 2), 16); return b; }
    }

    /// <summary>Writes a small compound file (the container Word uses for a locked document), version 3, 512-byte sectors.</summary>
    public class CompoundWriter
    {
        public class Node { public string Name; public byte Type; public byte[] Data; public List<Node> Kids = new List<Node>(); public int Index; public uint Start; public bool Red; public int Left = -1, Right = -1, Child = -1; }
        const uint End = 0xFFFFFFFE, FreeSect = 0xFFFFFFFF, FatSect = 0xFFFFFFFD, None = 0xFFFFFFFF;
        const int Sector = 512, Mini = 64, Cutoff = 4096;
        public readonly Node Root = new Node { Name = "Root Entry", Type = 5 };

        public Node Storage(Node parent, string name) { var n = new Node { Name = name, Type = 1 }; parent.Kids.Add(n); return n; }
        public Node Stream(Node parent, string name, byte[] data) { var n = new Node { Name = name, Type = 2, Data = data }; parent.Kids.Add(n); return n; }

        /// <summary>The order the format sorts siblings in: shorter names first, then by upper-case letters.</summary>
        static int Compare(Node a, Node b)
        {
            if (a.Name.Length != b.Name.Length) return a.Name.Length.CompareTo(b.Name.Length);
            return string.CompareOrdinal(a.Name.ToUpperInvariant(), b.Name.ToUpperInvariant());
        }

        /// <summary>Siblings as a balanced tree; the nodes on an unfinished bottom row are red, so every path has the same number of black ones.</summary>
        static int Tree(List<Node> sorted, int lo, int hi, int depth, int fullDepth)
        {
            if (lo > hi) return -1;
            int mid = (lo + hi + 1) / 2;
            var n = sorted[mid];
            n.Left = Tree(sorted, lo, mid - 1, depth + 1, fullDepth);
            n.Right = Tree(sorted, mid + 1, hi, depth + 1, fullDepth);
            n.Red = depth > fullDepth;
            return n.Index;
        }

        public byte[] ToBytes()
        {
            var all = new List<Node>();
            Action<Node> walk = null;
            walk = n => { n.Index = all.Count; all.Add(n); foreach (var k in n.Kids) walk(k); };
            walk(Root);
            foreach (var n in all.Where(x => x.Kids.Count > 0))
            {
                var sorted = n.Kids.OrderBy(k => k, Comparer<Node>.Create(Compare)).ToList();
                int full = (int)Math.Floor(Math.Log(sorted.Count + 1, 2)) - 1;   // depth of the last complete row
                n.Child = Tree(sorted, 0, sorted.Count - 1, 0, full);
            }

            // The small streams go in the mini stream, in 64-byte pieces; the rest get whole sectors.
            var miniStream = new MemoryStream(); var miniFat = new List<uint>();
            var bigData = new MemoryStream(); var fat = new List<uint>();
            foreach (var n in all.Where(x => x.Type == 2))
            {
                if (n.Data.Length == 0) { n.Start = End; continue; }
                if (n.Data.Length < Cutoff)
                {
                    n.Start = (uint)miniFat.Count;
                    int count = (n.Data.Length + Mini - 1) / Mini;
                    for (int i = 0; i < count; i++) miniFat.Add(i == count - 1 ? End : (uint)(miniFat.Count + 1));
                    miniStream.Write(n.Data, 0, n.Data.Length);
                    miniStream.Write(new byte[count * Mini - n.Data.Length], 0, count * Mini - n.Data.Length);
                }
                else n.Start = AddChain(fat, bigData, n.Data);
            }
            Root.Data = miniStream.ToArray();
            Root.Start = Root.Data.Length == 0 ? End : AddChain(fat, bigData, Root.Data);
            var miniFatBytes = new MemoryStream();
            foreach (var m in miniFat) miniFatBytes.Write(BitConverter.GetBytes(m), 0, 4);
            while (miniFatBytes.Length % Sector != 0) miniFatBytes.Write(BitConverter.GetBytes(FreeSect), 0, 4);
            uint firstMiniFat = miniFat.Count == 0 ? End : AddChain(fat, bigData, miniFatBytes.ToArray());
            int miniFatSectors = (int)(miniFatBytes.Length / Sector);

            var dir = new MemoryStream();
            foreach (var n in all) dir.Write(Entry(n), 0, 128);
            while (dir.Length % Sector != 0) dir.Write(Entry(null), 0, 128);
            uint firstDir = AddChain(fat, bigData, dir.ToArray());

            // The table of sectors, which also has to list its own sectors.
            int fatSectors = 1;
            while ((fat.Count + fatSectors) > fatSectors * (Sector / 4)) fatSectors++;
            if (fatSectors > 109) throw new InvalidOperationException("This year is too big to save as one locked document.");
            uint firstFat = (uint)fat.Count;
            for (int i = 0; i < fatSectors; i++) fat.Add(FatSect);
            while (fat.Count % (Sector / 4) != 0) fat.Add(FreeSect);

            var header = new byte[Sector];
            new byte[] { 0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1 }.CopyTo(header, 0);
            Put16(header, 0x18, 0x3E); Put16(header, 0x1A, 3); Put16(header, 0x1C, 0xFFFE); Put16(header, 0x1E, 9); Put16(header, 0x20, 6);
            Put32(header, 0x2C, (uint)fatSectors); Put32(header, 0x30, firstDir); Put32(header, 0x38, Cutoff);
            Put32(header, 0x3C, firstMiniFat); Put32(header, 0x40, (uint)miniFatSectors); Put32(header, 0x44, End); Put32(header, 0x48, 0);
            for (int i = 0; i < 109; i++) Put32(header, 0x4C + i * 4, i < fatSectors ? firstFat + (uint)i : FreeSect);

            var output = new MemoryStream();
            output.Write(header, 0, header.Length);
            bigData.WriteTo(output);
            foreach (var f in fat) output.Write(BitConverter.GetBytes(f), 0, 4);
            return output.ToArray();
        }

        static uint AddChain(List<uint> fat, MemoryStream data, byte[] bytes)
        {
            uint start = (uint)fat.Count;
            int count = Math.Max(1, (bytes.Length + Sector - 1) / Sector);
            for (int i = 0; i < count; i++) fat.Add(i == count - 1 ? End : (uint)(fat.Count + 1));
            data.Write(bytes, 0, bytes.Length);
            int pad = count * Sector - bytes.Length;
            data.Write(new byte[pad], 0, pad);
            return start;
        }

        static byte[] Entry(Node n)
        {
            var e = new byte[128];
            Put32(e, 68, None); Put32(e, 72, None); Put32(e, 76, None);
            if (n == null) return e;
            var name = Encoding.Unicode.GetBytes(n.Name);
            Buffer.BlockCopy(name, 0, e, 0, Math.Min(62, name.Length));
            Put16(e, 64, (ushort)(Math.Min(62, name.Length) + 2));
            e[66] = n.Type; e[67] = (byte)(n.Red ? 0 : 1);
            Put32(e, 68, n.Left < 0 ? None : (uint)n.Left); Put32(e, 72, n.Right < 0 ? None : (uint)n.Right); Put32(e, 76, n.Child < 0 ? None : (uint)n.Child);
            if (n.Type == 2 || n.Type == 5) { Put32(e, 116, n.Start); Put32(e, 120, (uint)(n.Data == null ? 0 : n.Data.Length)); }
            return e;
        }

        static void Put16(byte[] b, int at, ushort v) { BitConverter.GetBytes(v).CopyTo(b, at); }
        static void Put32(byte[] b, int at, uint v) { BitConverter.GetBytes(v).CopyTo(b, at); }
    }
}
