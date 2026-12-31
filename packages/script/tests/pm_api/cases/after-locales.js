const moment = new Date(Date.UTC(2024, 0, 5, 13, 4, 5, 67));
const zone = { timeZone: 'Asia/Bangkok' };
console.log(moment.toLocaleString('en-US', zone), '|', moment.toLocaleDateString('en-US', zone), '|', moment.toLocaleTimeString('en-US', zone));
console.log(moment.toLocaleDateString('en-CA', zone), '|', moment.toLocaleDateString('en-GB', zone), '|', moment.toLocaleString(undefined, zone));
console.log(moment.toLocaleString('en-US', { timeZone: 'America/New_York', hour12: false }));
console.log(moment.toLocaleString('en-US', { ...zone, dateStyle: 'full', timeStyle: 'short' }));
console.log(moment.toLocaleDateString('en-US', { ...zone, weekday: 'short', year: 'numeric', month: 'long', day: '2-digit' }));
console.log(new Date(Date.UTC(2024, 6, 5, 23)).toLocaleString('en-US', { timeZone: 'America/New_York' }));
console.log(new Date(NaN).toLocaleString());
console.log((1234567.891).toLocaleString(), (1234.5).toLocaleString('en-US', { style: 'currency', currency: 'USD' }), (5000).toLocaleString('en', { style: 'currency', currency: 'JPY' }));
console.log((0.256).toLocaleString('en-US', { style: 'percent' }), (1.005).toFixed(2), (1.005).toLocaleString('en-US', { maximumFractionDigits: 2 }), 12345678901234567890n.toLocaleString());
console.log(['résumé', 'Resume', 'resume', 'Zoo', 'apple', 'file10', 'file9', 'Ångström', '_x'].sort((a, b) => a.localeCompare(b)));
console.log('a'.localeCompare('B'), 'a'.localeCompare('A'), 'a'.localeCompare('á', 'en', { sensitivity: 'base' }), 'x10'.localeCompare('x9', undefined, { numeric: true }));
for (const wrong of [() => moment.toLocaleString('en-US', { timeZone: 'Mars/Base' }), () => (1).toLocaleString('en', { style: 'currency' }), () => (1).toLocaleString('x')]) {
  try { console.log(wrong()); } catch (error) { console.log(error.name); }
}
