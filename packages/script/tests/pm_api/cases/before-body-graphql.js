const { graphql } = pm.request.body;
console.log(pm.request.body.mode, graphql.query, graphql.variables, graphql.operationName);
graphql.variables = JSON.stringify({ id: 9 });
