const moment = require('moment');
const at = moment.utc('2020-02-29T10:20:30Z');
console.log(moment.version, at.format('YYYY-MM-DD HH:mm:ss'), at.clone().add(1, 'year').format('dddd D MMMM YYYY'), at.isLeapYear());
console.log(moment.duration(90, 'minutes').humanize(), moment.locale('th'), at.unix(), moment('nope', 'YYYY').isValid());
