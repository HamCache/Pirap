const lib = require('crypto-js');
console.log(lib.MD5('a').toString(), lib.SHA256('a').toString(lib.enc.Base64));
console.log(CryptoJS.HmacSHA256('message', 'key').toString(CryptoJS.enc.Hex));
console.log(CryptoJS.enc.Base64.stringify(CryptoJS.enc.Utf8.parse('ก')), CryptoJS.enc.Base64.parse('aGk=').toString(CryptoJS.enc.Utf8));
const sealed = CryptoJS.AES.encrypt('secret text', 'made-up').toString();
console.log(CryptoJS.AES.decrypt(sealed, 'made-up').toString(CryptoJS.enc.Utf8), sealed.startsWith('U2FsdGVkX1'));
console.log(CryptoJS.PBKDF2('made-up', 'salt', { keySize: 4, iterations: 3 }).toString(), CryptoJS.SHA3('a').toString().length);
const fixed = CryptoJS.AES.encrypt('x', CryptoJS.enc.Hex.parse('00112233445566778899aabbccddeeff'), { iv: CryptoJS.enc.Hex.parse('00'.repeat(16)) });
console.log(fixed.ciphertext.toString());
