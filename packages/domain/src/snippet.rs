#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Snippet {
    Status,
    ResponseTime,
    JsonValue,
    SaveToEnvironment,
    Header,
    SendRequest,
}

impl Snippet {
    pub const ALL: [Self; 6] = [
        Self::Status,
        Self::ResponseTime,
        Self::JsonValue,
        Self::SaveToEnvironment,
        Self::Header,
        Self::SendRequest,
    ];

    pub fn code(self) -> &'static str {
        match self {
            Self::Status => {
                "pm.test(\"status is 200\", () => {\n  pm.response.to.have.status(200);\n});"
            }
            Self::ResponseTime => {
                "pm.test(\"faster than 200 ms\", () => {\n  pm.expect(pm.response.responseTime)\n    .to.be.below(200);\n});"
            }
            Self::JsonValue => {
                "pm.test(\"has an id\", () => {\n  pm.expect(pm.response.json().id).to.exist;\n});"
            }
            Self::SaveToEnvironment => {
                "const data = pm.response.json();\npm.environment.set(\"id\", data.id);"
            }
            Self::Header => {
                "pm.test(\"has Content-Type\", () => {\n  pm.response.to.have.header(\"Content-Type\");\n});"
            }
            Self::SendRequest => {
                "pm.sendRequest(pm.request.url.toString(), (err, res) => {\n  console.log(err ? err.message : res.code);\n});"
            }
        }
    }
}
