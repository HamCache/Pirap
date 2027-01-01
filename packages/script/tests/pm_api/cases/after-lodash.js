const order = pm.response.json();
console.log(_.pluck(order.items, 'sku').join(), _.VERSION.split('.')[0], _.sum([1, 2]), _.get(order, 'buyer.tags[0]'));
const lodash = require('lodash');
console.log(lodash.VERSION, lodash.map(order.items, 'sku').join(), lodash.chunk([1, 2, 3], 2).length, lodash.camelCase('order id'));
console.log(lodash.template('hello <%= name %>')({ name: 'x' }), lodash.isEqual({ a: [1] }, { a: [1] }));
