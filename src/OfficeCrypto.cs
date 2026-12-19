// Fido - opening password-protected Word documents.
// A Word file saved with a password is a "compound file" holding two streams: EncryptionInfo (how it was locked)
// and EncryptedPackage (the real .docx, locked with AES). This follows Microsoft's published format (MS-OFFCRYPTO,
// "agile encryption", used by Word 2010 and later). The password is used only in memory and is never saved.

using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Security.Cryptography;
using System.Text;
using System.Xml;

namespace Fido
{
    public class WrongPasswordException : Exception { public WrongPasswordException() : base("The password didn't open this document.") { } }
    public class PasswordNeededException : Exception { public PasswordNeededException() : base("This document has a password.") { } }

    /// <summary>Reads streams out of a compound file (the old Office container), enough for locked documents.</summary>
    public class CompoundFile
    {
        static readonly byte[] Magic = { 0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1 };
        const uint EndOfChain = 0xFFFFFFFE, Free = 0xFFFFFFFF;
        readonly byte[] _d;
        readonly int _sector, _mini;
        readonly uint _cutoff;
        readonly List<uint> _fat = new List<uint>(), _miniFat = new List<uint>();
        readonly Dictionary<string, KeyValuePair<uint, long>> _streams = new Dictionary<string, KeyValuePair<uint, long>>(StringComparer.OrdinalIgnoreCase);
        byte[] _miniStream;

        public static bool IsCompound(byte[] d) { return d.Length >= 512 && d.Take(8).SequenceEqual(Magic); }

        public CompoundFile(byte[] data)
        {
            if (!IsCompound(data)) throw new InvalidDataException("Not a compound file.");
            _d = data;
            _sector = 1 << BitConverter.ToUInt16(_d, 0x1E);
            _mini = 1 << BitConverter.ToUInt16(_d, 0x20);
            _cutoff = BitConverter.ToUInt32(_d, 0x38);
            uint firstDir = BitConverter.ToUInt32(_d, 0x30), firstMiniFat = BitConverter.ToUInt32(_d, 0x3C);
            uint firstDifat = BitConverter.ToUInt32(_d, 0x44), numDifat = BitConverter.ToUInt32(_d, 0x48);
            var difat = new List<uint>();
            for (int i = 0; i < 109; i++) difat.Add(BitConverter.ToUInt32(_d, 0x4C + i * 4));
            uint ds = firstDifat;
            for (uint n = 0; n < numDifat && ds < EndOfChain; n++)
            {
                int off = Offset(ds), per = _sector / 4 - 1;
                for (int i = 0; i < per; i++) difat.Add(BitConverter.ToUInt32(_d, off + i * 4));
                ds = BitConverter.ToUInt32(_d, off + per * 4);
            }
            foreach (var s in difat)
            {
                if (s >= EndOfChain) continue;
                int off = Offset(s);
                for (int i = 0; i < _sector / 4; i++) _fat.Add(BitConverter.ToUInt32(_d, off + i * 4));
            }
            var mf = Chain(firstMiniFat);
            for (int i = 0; i + 4 <= mf.Length; i += 4) _miniFat.Add(BitConverter.ToUInt32(mf, i));
            var dir = Chain(firstDir);
            uint rootStart = 0; long rootSize = 0;
            for (int e = 0; e + 128 <= dir.Length; e += 128)
            {
                int nameLen = BitConverter.ToUInt16(dir, e + 64);
                byte type = dir[e + 66];
                if (type == 0 || nameLen < 2) continue;
                string name = Encoding.Unicode.GetString(dir, e, Math.Min(64, nameLen) - 2);
                uint start = BitConverter.ToUInt32(dir, e + 116);
                long size = _sector == 512 ? BitConverter.ToUInt32(dir, e + 120) : BitConverter.ToInt64(dir, e + 120);
                if (type == 5) { rootStart = start; rootSize = size; }
                else if (type == 2) _streams[name] = new KeyValuePair<uint, long>(start, size);
            }
            _miniStream = rootSize > 0 ? Chain(rootStart) : new byte[0];
        }

        int Offset(uint sector)
        {
            long off = (long)(sector + 1) * _sector;
            if (off < 0 || off + _sector > _d.Length) throw new InvalidDataException("The document is damaged.");
            return (int)off;
        }

        byte[] Chain(uint start)
        {
            var ms = new MemoryStream();
            var seen = new HashSet<uint>();
            for (uint s = start; s < EndOfChain && s != Free; s = s < _fat.Count ? _fat[(int)s] : EndOfChain)
            {
                if (!seen.Add(s)) throw new InvalidDataException("The document is damaged.");
                ms.Write(_d, Offset(s), _sector);
            }
            return ms.ToArray();
        }

        byte[] MiniChain(uint start)
        {
            var ms = new MemoryStream();
            var seen = new HashSet<uint>();
            for (uint s = start; s < EndOfChain && s != Free; s = s < _miniFat.Count ? _miniFat[(int)s] : EndOfChain)
            {
                if (!seen.Add(s)) throw new InvalidDataException("The document is damaged.");
                long off = (long)s * _mini;
                if (off + _mini > _miniStream.Length) throw new InvalidDataException("The document is damaged.");
                ms.Write(_miniStream, (int)off, _mini);
            }
            return ms.ToArray();
        }

        public bool Has(string name) { return _streams.ContainsKey(name); }

        public byte[] Read(string name)
        {
            KeyValuePair<uint, long> st;
            if (!_streams.TryGetValue(name, out st)) throw new InvalidDataException("Missing part: " + name);
            var all = st.Value < _cutoff ? MiniChain(st.Key) : Chain(st.Key);
            if (all.Length < st.Value) throw new InvalidDataException("The document is damaged.");
            Array.Resize(ref all, (int)st.Value);
            return all;
        }
    }

    public static class OfficeCrypto
    {
        static readonly byte[] BlockVerifierInput = { 0xfe, 0xa7, 0xd2, 0x76, 0x3b, 0x4b, 0x9e, 0x79 };
        static readonly byte[] BlockVerifierValue = { 0xd7, 0xaa, 0x0f, 0x6d, 0x30, 0x61, 0x34, 0x4e };
        static readonly byte[] BlockKey = { 0x14, 0x6e, 0x0b, 0xe7, 0xab, 0xac, 0xd0, 0xd6 };

        /// <summary>Is this a Word (or other Office) file locked with a password?</summary>
        public static bool IsLocked(byte[] data)
        {
            if (!CompoundFile.IsCompound(data)) return false;
            try { var cf = new CompoundFile(data); return cf.Has("EncryptionInfo") && cf.Has("EncryptedPackage"); }
            catch { return false; }
        }

        /// <summary>Unlocks a password-protected Office file and returns the plain .docx inside it.</summary>
        public static byte[] Unlock(byte[] data, string password)
        {
            if (password == null) throw new PasswordNeededException();
            var cf = new CompoundFile(data);
            var info = cf.Read("EncryptionInfo");
            var package = cf.Read("EncryptedPackage");
            int major = BitConverter.ToUInt16(info, 0), minor = BitConverter.ToUInt16(info, 2);
            if (major == 4 && minor == 4) return Agile(info, package, password);
            throw new NotSupportedException("This document uses an older kind of password protection that Fido can't open yet. Open it in Word, and save it again with the same password; then Fido can import it.");
        }

        class Params
        {
            public byte[] Salt; public int BlockSize, KeyBits, HashSize, SpinCount; public string Hash;
            public static Params From(XmlElement e)
            {
                Func<string, int> I = n => e.HasAttribute(n) ? int.Parse(e.GetAttribute(n)) : 0;
                return new Params { Salt = Convert.FromBase64String(e.GetAttribute("saltValue")), BlockSize = I("blockSize"), KeyBits = I("keyBits"), HashSize = I("hashSize"), SpinCount = I("spinCount"), Hash = e.GetAttribute("hashAlgorithm") };
            }
        }

        static HashAlgorithm MakeHash(string name)
        {
            switch ((name ?? "").ToUpperInvariant())
            {
                case "SHA1": return SHA1.Create();
                case "SHA256": return SHA256.Create();
                case "SHA384": return SHA384.Create();
                case "SHA512": return SHA512.Create();
                default: throw new NotSupportedException("Unknown hash in the document: " + name);
            }
        }

        static byte[] H(HashAlgorithm h, params byte[][] parts)
        {
            h.Initialize();
            var all = parts.SelectMany(p => p).ToArray();
            return h.ComputeHash(all);
        }

        static byte[] Fit(byte[] b, int len, byte pad)
        {
            var r = new byte[len];
            for (int i = 0; i < len; i++) r[i] = i < b.Length ? b[i] : pad;
            return r;
        }

        static byte[] AesCbc(byte[] key, byte[] iv, byte[] data)
        {
            using (var aes = Aes.Create())
            {
                aes.Key = key; aes.IV = iv; aes.Mode = CipherMode.CBC; aes.Padding = PaddingMode.None;
                using (var d = aes.CreateDecryptor()) return d.TransformFinalBlock(data, 0, data.Length - data.Length % 16);
            }
        }

        static byte[] Agile(byte[] info, byte[] package, string password)
        {
            var doc = new XmlDocument { XmlResolver = null };
            doc.LoadXml(Encoding.UTF8.GetString(info, 8, info.Length - 8).TrimEnd('\0'));
            var ns = new XmlNamespaceManager(doc.NameTable);
            ns.AddNamespace("e", "http://schemas.microsoft.com/office/2006/encryption");
            ns.AddNamespace("p", "http://schemas.microsoft.com/office/2006/keyEncryptor/password");
            var keyData = Params.From((XmlElement)doc.SelectSingleNode("//e:keyData", ns));
            var ek = (XmlElement)doc.SelectSingleNode("//p:encryptedKey", ns);
            if (ek == null) throw new NotSupportedException("This document is locked with a certificate, not a password.");
            var p = Params.From(ek);
            using (var h = MakeHash(p.Hash))
            {
                byte[] hash = H(h, p.Salt, Encoding.Unicode.GetBytes(password));
                for (int i = 0; i < p.SpinCount; i++) hash = H(h, BitConverter.GetBytes(i), hash);
                Func<byte[], byte[]> keyFor = block => Fit(H(h, hash, block), p.KeyBits / 8, 0x36);
                var input = AesCbc(keyFor(BlockVerifierInput), p.Salt, Convert.FromBase64String(ek.GetAttribute("encryptedVerifierHashInput")));
                var expected = AesCbc(keyFor(BlockVerifierValue), p.Salt, Convert.FromBase64String(ek.GetAttribute("encryptedVerifierHashValue")));
                var actual = H(h, Fit(input, p.Salt.Length, 0));
                if (!actual.Take(p.HashSize).SequenceEqual(expected.Take(p.HashSize))) throw new WrongPasswordException();
                var secret = Fit(AesCbc(keyFor(BlockKey), p.Salt, Convert.FromBase64String(ek.GetAttribute("encryptedKeyValue"))), keyData.KeyBits / 8, 0);
                return DecryptPackage(package, secret, keyData);
            }
        }

        static byte[] DecryptPackage(byte[] package, byte[] key, Params keyData)
        {
            long size = BitConverter.ToInt64(package, 0);
            var output = new MemoryStream();
            using (var h = MakeHash(keyData.Hash))
            {
                for (int seg = 0, off = 8; off < package.Length; seg++, off += 4096)
                {
                    int len = Math.Min(4096, package.Length - off);
                    var chunk = new byte[len];
                    Buffer.BlockCopy(package, off, chunk, 0, len);
                    var iv = Fit(H(h, keyData.Salt, BitConverter.GetBytes(seg)), keyData.BlockSize, 0x36);
                    var plain = AesCbc(key, iv, chunk);
                    output.Write(plain, 0, plain.Length);
                }
            }
            var all = output.ToArray();
            if (size < 0 || size > all.Length) throw new InvalidDataException("The document is damaged.");
            Array.Resize(ref all, (int)size);
            return all;
        }
    }
}
