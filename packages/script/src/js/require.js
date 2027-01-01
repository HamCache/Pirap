const packages = new Map();
const modules = new Map();
const makeRequire = (base) => (wanted) => runModule(native.resolveInPackage(base, text(wanted)));
const runModule = (name) => {
  if (modules.has(name)) return modules.get(name).exports;
  const { isModule, json, make } = native.packageModule(name);
  if (isModule) {
    const exports = native.runPackageModule(name, runModule);
    modules.set(name, { exports });
    return exports;
  }
  const module = { exports: {}, id: name, filename: name, loaded: false, children: [], paths: [] };
  modules.set(name, module);
  try {
    if (json === undefined) {
      const run = make(globalThis, { env: { NODE_ENV: 'production' } });
      const folder = name.slice(0, name.lastIndexOf('/'));
      run.call(module.exports, module.exports, makeRequire(name), module, name, folder);
    } else {
      module.exports = parse(json);
    }
    module.loaded = true;
    return module.exports;
  } catch (error) {
    modules.delete(name);
    throw error;
  }
};
const requirePackage = (typed) => {
  const wanted = text(typed);
  if (!packages.has(wanted)) packages.set(wanted, runModule(native.package(wanted, here())));
  return packages.get(wanted);
};
