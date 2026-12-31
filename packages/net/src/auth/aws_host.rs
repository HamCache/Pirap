const DOMAINS: [&str; 3] = [".amazonaws.com", ".amazonaws.com.cn", ".api.aws"];
const SIGNED_AS_THE_HOST_SAYS: [&str; 72] = [
    "access-analyzer",
    "acm",
    "aoss",
    "apigateway",
    "application-autoscaling",
    "appsync",
    "athena",
    "autoscaling",
    "backup",
    "batch",
    "bedrock",
    "cloudformation",
    "cloudfront",
    "cloudtrail",
    "codeartifact",
    "codebuild",
    "codecommit",
    "codedeploy",
    "codepipeline",
    "cognito-identity",
    "cognito-idp",
    "comprehend",
    "config",
    "dynamodb",
    "ebs",
    "ec2",
    "ecr",
    "ecs",
    "eks",
    "elasticache",
    "elasticbeanstalk",
    "elasticfilesystem",
    "elasticloadbalancing",
    "elasticmapreduce",
    "es",
    "events",
    "firehose",
    "glue",
    "guardduty",
    "iam",
    "inspector2",
    "iot",
    "kafka",
    "kinesis",
    "kms",
    "lambda",
    "logs",
    "monitoring",
    "mq",
    "organizations",
    "pipes",
    "polly",
    "quicksight",
    "rds",
    "rds-data",
    "redshift",
    "redshift-data",
    "rekognition",
    "route53",
    "s3tables",
    "s3vectors",
    "scheduler",
    "secretsmanager",
    "securityhub",
    "sns",
    "sqs",
    "ssm",
    "states",
    "sts",
    "textract",
    "translate",
    "xray",
];
const SIGNED_AS_ANOTHER: [(&str, &str); 16] = [
    ("api.ecr", "ecr"),
    ("api.ecr-public", "ecr-public"),
    ("api.pricing", "pricing"),
    ("api.sagemaker", "sagemaker"),
    ("appconfigdata", "appconfig"),
    ("bedrock-agent", "bedrock"),
    ("bedrock-agent-runtime", "bedrock"),
    ("bedrock-runtime", "bedrock"),
    ("email", "ses"),
    ("ingest.timestream", "timestream"),
    ("models-v2-lex", "lex"),
    ("oidc", "sso-oauth"),
    ("query.timestream", "timestream"),
    ("runtime-v2-lex", "lex"),
    ("runtime.sagemaker", "sagemaker"),
    ("streams.dynamodb", "dynamodb"),
];
const NAMED_AFTER_THE_REGION: [&str; 2] = ["aoss", "es"];

#[derive(Default)]
pub struct Endpoint<'a> {
    pub service: Option<&'static str>,
    pub region: Option<&'a str>,
}

pub fn read(host: &str) -> Endpoint<'_> {
    let mut names = DOMAINS.iter();
    let Some(name) = names.find_map(|domain| host.strip_suffix(domain)) else {
        return Endpoint::default();
    };
    let mut labels: Vec<&str> = name.split('.').collect();
    if let [_, .., region, last] = labels[..]
        && is_region(region)
        && let Some(service) = one_of(&NAMED_AFTER_THE_REGION, last)
    {
        return Endpoint {
            service: Some(service),
            region: Some(region),
        };
    }
    let is_private = labels.pop_if(|last| *last == "vpce").is_some();
    let region = labels.pop_if(|last| is_region(last));
    let is_dual_stack = labels.pop_if(|last| *last == "dualstack").is_some();
    let Some(last) = labels.pop() else {
        return Endpoint {
            service: None,
            region,
        };
    };
    let old_region = last.strip_prefix("s3-").filter(|rest| is_region(rest));
    if region.is_none() && old_region.is_some() {
        return Endpoint {
            service: Some("s3"),
            region: old_region,
        };
    }
    let last = last.strip_suffix("-fips").unwrap_or(last);
    let service = like_s3(last).or_else(|| {
        if is_dual_stack {
            return None;
        }
        if last == "execute-api" {
            return Some("execute-api");
        }
        if is_private && labels.first()?.starts_with("vpce-") {
            labels.remove(0);
        }
        labels.push(last);
        of_a_whole_name(&labels.join("."))
    });
    Endpoint { service, region }
}

fn like_s3(label: &str) -> Option<&'static str> {
    match label {
        "s3" | "s3-accelerate" | "s3-accesspoint" | "s3-control" => Some("s3"),
        "s3-object-lambda" => Some("s3-object-lambda"),
        "s3-outposts" => Some("s3-outposts"),
        zone if zone.starts_with("s3express-") => Some("s3express"),
        _ => None,
    }
}

fn of_a_whole_name(name: &str) -> Option<&'static str> {
    let renamed = SIGNED_AS_ANOTHER.iter().find(|(known, _)| *known == name);
    renamed
        .map(|(_, service)| *service)
        .or_else(|| one_of(&SIGNED_AS_THE_HOST_SAYS, name))
}

fn one_of(known: &[&'static str], name: &str) -> Option<&'static str> {
    known.iter().copied().find(|known| *known == name)
}

fn is_region(label: &str) -> bool {
    let parts: Vec<&str> = label.split('-').collect();
    let (area, place, number) = match parts[..] {
        [area, place, number] | [area, "gov", place, number] => (area, place, number),
        _ => return false,
    };
    let is_word = |text: &str| text.bytes().all(|byte| byte.is_ascii_lowercase());
    area.len() == 2
        && is_word(area)
        && !place.is_empty()
        && is_word(place)
        && !number.is_empty()
        && number.bytes().all(|byte| byte.is_ascii_digit())
}
