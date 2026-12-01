//! 决策域 codec：OpenAI Decisions ↔ TypeSafe System One。
//!
//! 只做决策域请求/响应形状转换，不进入聊天 `SemanticRequest`。原生直发
//! 不经过本模块；只有兄弟形状互译才调用这里。

use serde_json::{Map, Value, json};

use crate::json_py::py_json_dumps;
use crate::semantic::Usage;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecisionProtocol {
    OpenAiDecisions,
    SystemOne,
}

impl DecisionProtocol {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "openai_decisions" => Some(Self::OpenAiDecisions),
            "systemone" => Some(Self::SystemOne),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::OpenAiDecisions => "openai_decisions",
            Self::SystemOne => "systemone",
        }
    }

    pub fn endpoint_key(self) -> &'static str {
        self.as_str()
    }
}

#[derive(Debug, Clone, Default)]
pub struct DecisionKeys {
    pub question_names: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct DecisionError {
    pub status: u16,
    pub message: String,
}

impl DecisionError {
    fn bad_request(message: impl Into<String>) -> Self {
        Self {
            status: 400,
            message: message.into(),
        }
    }

    fn bad_gateway(message: impl Into<String>) -> Self {
        Self {
            status: 502,
            message: message.into(),
        }
    }
}

const DECISIONS_ALLOWED: &[&str] = &["model", "input", "questions"];
const SYSTEMONE_ALLOWED: &[&str] = &["model", "state", "questions", "images"];

pub fn validate_request(protocol: DecisionProtocol, body: &Value) -> Result<(), DecisionError> {
    let Some(map) = body.as_object() else {
        return Err(DecisionError::bad_request("the body isn't a JSON object"));
    };
    if map
        .get("model")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .is_none()
    {
        return Err(DecisionError::bad_request(
            "name the model: \"model\" is required",
        ));
    }
    if map.get("stream").map(crate::python_semantics::py_bool) == Some(true) {
        return Err(DecisionError::bad_request(
            "decision APIs are non-streaming: stream=true is not supported",
        ));
    }
    match protocol {
        DecisionProtocol::OpenAiDecisions => {
            let Some(Value::Array(questions)) = map.get("questions") else {
                return Err(DecisionError::bad_request(
                    "questions must be a non-empty array",
                ));
            };
            if questions.is_empty() || questions.len() > 400 {
                return Err(DecisionError::bad_request(
                    "questions must contain 1..=400 items",
                ));
            }
            for (index, question) in questions.iter().enumerate() {
                validate_decision_question(question, index)?;
            }
        }
        DecisionProtocol::SystemOne => {
            let Some(Value::Object(questions)) = map.get("questions") else {
                return Err(DecisionError::bad_request(
                    "questions must be a non-empty object",
                ));
            };
            if questions.is_empty() {
                return Err(DecisionError::bad_request("questions must not be empty"));
            }
            for (name, question) in questions {
                validate_systemone_question(name, question)?;
            }
        }
    }
    Ok(())
}

fn validate_decision_question(question: &Value, index: usize) -> Result<(), DecisionError> {
    let Some(map) = question.as_object() else {
        return Err(DecisionError::bad_request(format!(
            "questions[{index}] must be an object"
        )));
    };
    match map.get("type").and_then(Value::as_str).unwrap_or("") {
        "predicate" => {}
        "choice" => {
            let Some(Value::Array(choices)) = map.get("choices") else {
                return Err(DecisionError::bad_request(format!(
                    "questions[{index}].choices must be a non-empty array"
                )));
            };
            if choices.is_empty() {
                return Err(DecisionError::bad_request(format!(
                    "questions[{index}].choices must not be empty"
                )));
            }
        }
        "score" => {
            let Some(Value::Array(levels)) = map.get("levels") else {
                return Err(DecisionError::bad_request(format!(
                    "questions[{index}].levels must be a non-empty array"
                )));
            };
            if levels.is_empty() {
                return Err(DecisionError::bad_request(format!(
                    "questions[{index}].levels must not be empty"
                )));
            }
        }
        other => {
            return Err(DecisionError::bad_request(format!(
                "questions[{index}].type {other:?} is not predicate/choice/score"
            )));
        }
    }
    Ok(())
}

fn validate_systemone_question(name: &str, question: &Value) -> Result<(), DecisionError> {
    let Some(map) = question.as_object() else {
        return Err(DecisionError::bad_request(format!(
            "questions.{name} must be an object"
        )));
    };
    match map.get("type").and_then(Value::as_str).unwrap_or("") {
        "noul" => {}
        "choice" => {
            if map.get("criteria").is_none() {
                return Err(DecisionError::bad_request(format!(
                    "questions.{name}.criteria is required"
                )));
            }
        }
        "score" => {
            if map.get("criteria").is_none() {
                return Err(DecisionError::bad_request(format!(
                    "questions.{name}.criteria is required"
                )));
            }
        }
        other => {
            return Err(DecisionError::bad_request(format!(
                "questions.{name}.type {other:?} is not noul/choice/score"
            )));
        }
    }
    Ok(())
}

pub fn decisions_as_systemone(body: &Value) -> Result<(Value, DecisionKeys), DecisionError> {
    let map = body
        .as_object()
        .ok_or_else(|| DecisionError::bad_request("the body isn't a JSON object"))?;
    reject_unknown(map, DECISIONS_ALLOWED, "Decisions")?;
    let mut out = Map::new();
    out.insert("model".to_owned(), map.get("model").cloned().unwrap_or(Value::Null));
    let mut images: Vec<Value> = Vec::new();
    match map.get("input") {
        Some(Value::String(text)) => {
            out.insert("state".to_owned(), json!(text));
        }
        Some(Value::Array(items)) => {
            let mut messages = Vec::new();
            for item in items {
                let Some(item) = item.as_object() else {
                    return Err(DecisionError::bad_request(
                        "Decisions input items must be objects or a string",
                    ));
                };
                if item.get("type").and_then(Value::as_str) != Some("message") {
                    return Err(DecisionError::bad_request(format!(
                        "Decisions input item type {:?} has no System One counterpart",
                        item.get("type")
                    )));
                }
                let role = item.get("role").and_then(Value::as_str).unwrap_or("user");
                let mut message = Map::new();
                message.insert("role".to_owned(), json!(role));
                let mut texts: Vec<String> = Vec::new();
                let mut refusal: Option<String> = None;
                match item.get("content") {
                    Some(Value::String(text)) => texts.push(text.clone()),
                    Some(Value::Array(parts)) => {
                        for part in parts {
                            let Some(part) = part.as_object() else {
                                return Err(DecisionError::bad_request(
                                    "Decisions content parts must be objects",
                                ));
                            };
                            match part.get("type").and_then(Value::as_str).unwrap_or("") {
                                "input_text" | "output_text" | "text" => {
                                    if let Some(text) = part.get("text").and_then(Value::as_str) {
                                        texts.push(text.to_owned());
                                    }
                                }
                                "input_json" => {
                                    if let Some(data) = part.get("data") {
                                        texts.push(py_json_dumps(data));
                                    }
                                }
                                "input_image" => {
                                    if let Some(url) = part
                                        .get("image_url")
                                        .and_then(Value::as_str)
                                        .or_else(|| part.get("file_id").and_then(Value::as_str))
                                    {
                                        images.push(json!(url));
                                    }
                                }
                                "refusal" => {
                                    refusal = part
                                        .get("refusal")
                                        .and_then(Value::as_str)
                                        .map(str::to_owned);
                                }
                                other => {
                                    return Err(DecisionError::bad_request(format!(
                                        "Decisions content part {other:?} has no System One counterpart"
                                    )));
                                }
                            }
                        }
                    }
                    None => {}
                    Some(_) => {
                        return Err(DecisionError::bad_request(
                            "Decisions message content must be string or array",
                        ));
                    }
                }
                message.insert("content".to_owned(), json!(texts.join("\n")));
                if let Some(refusal) = refusal {
                    message.insert("refusal".to_owned(), json!(refusal));
                }
                messages.push(Value::Object(message));
            }
            out.insert("state".to_owned(), json!({"messages": messages}));
        }
        _ => {
            return Err(DecisionError::bad_request(
                "Decisions input must be a string or message array",
            ));
        }
    }
    if !images.is_empty() {
        out.insert("images".to_owned(), Value::Array(images));
    }
    let (questions, keys) = decisions_questions_to_systemone(map.get("questions"))?;
    out.insert("questions".to_owned(), questions);
    Ok((Value::Object(out), keys))
}

fn decisions_questions_to_systemone(
    questions: Option<&Value>,
) -> Result<(Value, DecisionKeys), DecisionError> {
    let Some(Value::Array(questions)) = questions else {
        return Err(DecisionError::bad_request("questions must be an array"));
    };
    let mut out = Map::new();
    let mut names = Vec::new();
    for (index, question) in questions.iter().enumerate() {
        let map = question
            .as_object()
            .ok_or_else(|| DecisionError::bad_request("question must be an object"))?;
        let name = map
            .get("name")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .unwrap_or_else(|| format!("question_{index}"));
        if names.iter().any(|existing| existing == &name) {
            return Err(DecisionError::bad_request(format!(
                "duplicate question name {name}"
            )));
        }
        names.push(name.clone());
        let kind = map.get("type").and_then(Value::as_str).unwrap_or("");
        let mut entry = Map::new();
        match kind {
            "predicate" => {
                entry.insert("type".to_owned(), json!("noul"));
            }
            "choice" => {
                entry.insert("type".to_owned(), json!("choice"));
                let mut criteria = Map::new();
                if let Some(Value::Array(choices)) = map.get("choices") {
                    for choice in choices {
                        let (key, description) = choice_value(choice)?;
                        criteria.insert(key, description);
                    }
                }
                entry.insert("criteria".to_owned(), Value::Object(criteria));
            }
            "score" => {
                entry.insert("type".to_owned(), json!("score"));
                let mut criteria = Vec::new();
                if let Some(Value::Array(levels)) = map.get("levels") {
                    for level in levels {
                        let label = level
                            .get("label")
                            .and_then(Value::as_str)
                            .ok_or_else(|| {
                                DecisionError::bad_request("score level label is required")
                            })?;
                        let description = level.get("description").and_then(Value::as_str);
                        criteria.push(json!(match description {
                            Some(description) => format!("{label}: {description}"),
                            None => label.to_owned(),
                        }));
                    }
                }
                entry.insert("criteria".to_owned(), Value::Array(criteria));
            }
            _ => unreachable!("validated question type"),
        }
        if let Some(instructions) = map.get("instructions") {
            entry.insert("instructions".to_owned(), instructions.clone());
        }
        out.insert(name, Value::Object(entry));
    }
    Ok((Value::Object(out), DecisionKeys { question_names: names }))
}

fn choice_value(choice: &Value) -> Result<(String, Value), DecisionError> {
    if let Some(text) = choice.as_str() {
        return Ok((text.to_owned(), Value::Null));
    }
    if let Some(boolean) = choice.as_bool() {
        return Ok((boolean.to_string(), Value::Null));
    }
    let Some(map) = choice.as_object() else {
        return Err(DecisionError::bad_request("choice must be string/bool/object"));
    };
    let value = map
        .get("value")
        .ok_or_else(|| DecisionError::bad_request("choice.value is required"))?;
    let key = match value {
        Value::String(text) => text.clone(),
        Value::Bool(boolean) => boolean.to_string(),
        _ => return Err(DecisionError::bad_request("choice.value must be string or bool")),
    };
    let description = map.get("description").cloned().unwrap_or(Value::Null);
    Ok((key, description))
}

pub fn systemone_as_decisions(body: &Value) -> Result<(Value, DecisionKeys), DecisionError> {
    let map = body
        .as_object()
        .ok_or_else(|| DecisionError::bad_request("the body isn't a JSON object"))?;
    reject_unknown(map, SYSTEMONE_ALLOWED, "System One")?;
    let mut out = Map::new();
    out.insert("model".to_owned(), map.get("model").cloned().unwrap_or(Value::Null));
    match map.get("state") {
        Some(Value::String(text)) => {
            out.insert("input".to_owned(), json!(text));
        }
        Some(Value::Object(state)) if state.get("messages").is_some() => {
            let mut input = Vec::new();
            if let Some(Value::Array(messages)) = state.get("messages") {
                for message in messages {
                    let Some(message) = message.as_object() else {
                        continue;
                    };
                    let role = message.get("role").and_then(Value::as_str).unwrap_or("user");
                    let content = message.get("content").cloned().unwrap_or(json!(""));
                    input.push(json!({"type": "message", "role": role, "content": content}));
                }
            }
            out.insert("input".to_owned(), Value::Array(input));
        }
        Some(Value::Object(_)) | Some(Value::Array(_)) => {
            out.insert(
                "input".to_owned(),
                json!([{
                    "type": "message",
                    "role": "user",
                    "content": [{"type": "input_json", "data": map.get("state").cloned().unwrap_or(Value::Null)}]
                }]),
            );
        }
        Some(other) => {
            out.insert(
                "input".to_owned(),
                json!([{
                    "type": "message",
                    "role": "user",
                    "content": [{"type": "input_text", "text": py_json_dumps(other)}]
                }]),
            );
        }
        None => return Err(DecisionError::bad_request("state is required")),
    }
    let (questions, keys) = systemone_questions_to_decisions(map.get("questions"))?;
    out.insert("questions".to_owned(), questions);
    Ok((Value::Object(out), keys))
}

fn systemone_questions_to_decisions(
    questions: Option<&Value>,
) -> Result<(Value, DecisionKeys), DecisionError> {
    let Some(Value::Object(questions)) = questions else {
        return Err(DecisionError::bad_request("questions must be an object"));
    };
    let mut out = Vec::new();
    let mut names = Vec::new();
    for (name, question) in questions {
        names.push(name.clone());
        let map = question
            .as_object()
            .ok_or_else(|| DecisionError::bad_request("question must be an object"))?;
        let mut entry = Map::new();
        entry.insert("name".to_owned(), json!(name));
        match map.get("type").and_then(Value::as_str).unwrap_or("") {
            "noul" => {
                entry.insert("type".to_owned(), json!("predicate"));
            }
            "choice" => {
                entry.insert("type".to_owned(), json!("choice"));
                let mut choices = Vec::new();
                if let Some(Value::Object(criteria)) = map.get("criteria") {
                    for (key, description) in criteria {
                        let mut value = Map::new();
                        value.insert("value".to_owned(), json!(key));
                        if !description.is_null() {
                            value.insert("description".to_owned(), description.clone());
                        }
                        choices.push(Value::Object(value));
                    }
                }
                entry.insert("choices".to_owned(), Value::Array(choices));
            }
            "score" => {
                entry.insert("type".to_owned(), json!("score"));
                let mut levels = Vec::new();
                if let Some(Value::Array(criteria)) = map.get("criteria") {
                    for criterion in criteria {
                        let text = criterion.as_str().unwrap_or_default();
                        let (label, description) = text
                            .split_once(": ")
                            .map(|(label, description)| (label, Some(description)))
                            .unwrap_or((text, None));
                        let mut level = Map::new();
                        level.insert("label".to_owned(), json!(label));
                        if let Some(description) = description {
                            level.insert("description".to_owned(), json!(description));
                        }
                        levels.push(Value::Object(level));
                    }
                }
                entry.insert("levels".to_owned(), Value::Array(levels));
            }
            _ => unreachable!("validated question type"),
        }
        if let Some(instructions) = map.get("instructions") {
            entry.insert("instructions".to_owned(), instructions.clone());
        }
        out.push(Value::Object(entry));
    }
    Ok((Value::Array(out), DecisionKeys { question_names: names }))
}

fn reject_unknown(
    map: &Map<String, Value>,
    allowed: &[&str],
    label: &str,
) -> Result<(), DecisionError> {
    for key in map.keys() {
        if key == "stream" {
            continue;
        }
        if !allowed.contains(&key.as_str()) {
            return Err(DecisionError::bad_request(format!(
                "{label} field {key:?} has no counterpart"
            )));
        }
    }
    Ok(())
}

pub fn translate_response(
    source: DecisionProtocol,
    target: DecisionProtocol,
    response: &Value,
    keys: &DecisionKeys,
) -> Result<Value, DecisionError> {
    let Some(map) = response.as_object() else {
        return Err(DecisionError::bad_gateway("decision response isn't a JSON object"));
    };
    match (source, target) {
        (DecisionProtocol::OpenAiDecisions, DecisionProtocol::SystemOne) => {
            let Some(Value::Array(answers)) = map.get("answers") else {
                return Err(DecisionError::bad_gateway("decisions answers must be an array"));
            };
            let mut out = Map::new();
            out.insert("model".to_owned(), map.get("model").cloned().unwrap_or(Value::Null));
            let mut by_name = Map::new();
            for (index, answer) in answers.iter().enumerate() {
                let name = keys
                    .question_names
                    .get(index)
                    .cloned()
                    .unwrap_or_else(|| format!("question_{index}"));
                by_name.insert(name, translate_answer_to_systemone(answer)?);
            }
            out.insert("answers".to_owned(), Value::Object(by_name));
            if let Some(usage) = map.get("usage") {
                out.insert("usage".to_owned(), usage.clone());
            }
            Ok(Value::Object(out))
        }
        (DecisionProtocol::SystemOne, DecisionProtocol::OpenAiDecisions) => {
            let Some(Value::Object(answers)) = map.get("answers") else {
                return Err(DecisionError::bad_gateway("System One answers must be an object"));
            };
            let mut out = Map::new();
            out.insert("model".to_owned(), map.get("model").cloned().unwrap_or(Value::Null));
            let mut list = Vec::new();
            for name in &keys.question_names {
                match answers.get(name) {
                    Some(answer) => list.push(translate_answer_to_decisions(answer)?),
                    None => list.push(json!({"type": "refusal"})),
                }
            }
            out.insert("answers".to_owned(), Value::Array(list));
            if let Some(usage) = map.get("usage") {
                out.insert("usage".to_owned(), usage.clone());
            }
            Ok(Value::Object(out))
        }
        _ => Err(DecisionError::bad_request(
            "decision response source/target must be sibling shapes",
        )),
    }
}

fn translate_answer_to_systemone(answer: &Value) -> Result<Value, DecisionError> {
    let Some(answer) = answer.as_object() else {
        return Err(DecisionError::bad_gateway("decision answer must be an object"));
    };
    match answer.get("type").and_then(Value::as_str).unwrap_or("") {
        "predicate" => Ok(json!({
            "type": "noul",
            "noul": answer.get("probability").cloned().unwrap_or(Value::Null)
        })),
        "choice" => Ok(json!({
            "type": "choice",
            "choice": answer.get("choice").cloned().unwrap_or(Value::Null)
        })),
        "score" => Ok(json!({
            "type": "score",
            "score": answer.get("score").cloned().unwrap_or(Value::Null)
        })),
        "refusal" => Ok(json!({
            "type": "refusal",
            "refusal": answer.get("refusal").cloned().unwrap_or(Value::Null)
        })),
        other => Err(DecisionError::bad_gateway(format!(
            "decision answer type {other:?} has no System One counterpart"
        ))),
    }
}

fn translate_answer_to_decisions(answer: &Value) -> Result<Value, DecisionError> {
    let Some(answer) = answer.as_object() else {
        return Err(DecisionError::bad_gateway("System One answer must be an object"));
    };
    match answer.get("type").and_then(Value::as_str).unwrap_or("") {
        "noul" => Ok(json!({
            "type": "predicate",
            "probability": answer.get("noul").or_else(|| answer.get("probability")).cloned().unwrap_or(Value::Null)
        })),
        "choice" => Ok(json!({
            "type": "choice",
            "choice": answer.get("choice").cloned().unwrap_or(Value::Null)
        })),
        "score" => Ok(json!({
            "type": "score",
            "score": answer.get("score").cloned().unwrap_or(Value::Null)
        })),
        "refusal" => Ok(json!({
            "type": "refusal",
            "refusal": answer.get("refusal").cloned().unwrap_or(Value::Null)
        })),
        other => Err(DecisionError::bad_gateway(format!(
            "System One answer type {other:?} has no Decisions counterpart"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decisions_to_systemone_maps_questions_and_state() {
        let body = json!({
            "model": "m",
            "input": "ping",
            "questions": [
                {"name": "p", "type": "predicate"},
                {"type": "choice", "choices": ["a", {"value": "b", "description": "B"}]},
                {"name": "s", "type": "score", "levels": [
                    {"label": "low"}, {"label": "high", "description": "HIGH"}
                ]}
            ]
        });
        validate_request(DecisionProtocol::OpenAiDecisions, &body).unwrap();
        let (value, keys) = decisions_as_systemone(&body).unwrap();
        assert_eq!(value["state"], json!("ping"));
        assert_eq!(value["questions"]["p"]["type"], json!("noul"));
        assert_eq!(value["questions"]["question_1"]["criteria"]["a"], Value::Null);
        assert_eq!(value["questions"]["question_1"]["criteria"]["b"], json!("B"));
        assert_eq!(value["questions"]["s"]["criteria"], json!(["low", "high: HIGH"]));
        assert_eq!(keys.question_names, vec!["p", "question_1", "s"]);
    }

    #[test]
    fn systemone_to_decisions_maps_questions_and_state() {
        let body = json!({
            "model": "m",
            "state": "ping",
            "questions": {
                "p": {"type": "noul"},
                "c": {"type": "choice", "criteria": {"a": null}},
                "s": {"type": "score", "criteria": ["low", "high: HIGH"]}
            }
        });
        validate_request(DecisionProtocol::SystemOne, &body).unwrap();
        let (value, keys) = systemone_as_decisions(&body).unwrap();
        assert_eq!(value["input"], json!("ping"));
        assert_eq!(value["questions"][0]["type"], json!("predicate"));
        assert_eq!(value["questions"][1]["choices"][0]["value"], json!("a"));
        assert_eq!(value["questions"][2]["levels"][1]["description"], json!("HIGH"));
        assert_eq!(keys.question_names, vec!["p", "c", "s"]);
    }

    #[test]
    fn response_translation_preserves_answer_order() {
        let keys = DecisionKeys {
            question_names: vec!["p".to_owned(), "c".to_owned()],
        };
        let systemone = translate_response(
            DecisionProtocol::OpenAiDecisions,
            DecisionProtocol::SystemOne,
            &json!({"answers": [
                {"type": "predicate", "probability": 0.5},
                {"type": "choice", "choice": "a"}
            ]}),
            &keys,
        )
        .unwrap();
        assert_eq!(systemone["answers"]["p"]["noul"], json!(0.5));
        assert_eq!(systemone["answers"]["c"]["choice"], json!("a"));

        let decisions = translate_response(
            DecisionProtocol::SystemOne,
            DecisionProtocol::OpenAiDecisions,
            &systemone,
            &keys,
        )
        .unwrap();
        assert_eq!(decisions["answers"][0]["probability"], json!(0.5));
        assert_eq!(decisions["answers"][1]["choice"], json!("a"));
    }

    #[test]
    fn validation_rejects_streaming_and_unknown_fields() {
        let stream = json!({"model": "m", "stream": true, "input": "x", "questions": []});
        assert_eq!(
            validate_request(DecisionProtocol::OpenAiDecisions, &stream)
                .unwrap_err()
                .status,
            400
        );
        let unknown = json!({
            "model": "m", "input": "x",
            "questions": [{"type": "predicate"}],
            "unknown": true
        });
        let error = decisions_as_systemone(&unknown).unwrap_err();
        assert!(error.message.contains("unknown"));
    }
}

pub fn parse_usage(value: &Value) -> Usage {
    let Some(usage) = value.get("usage").and_then(Value::as_object) else {
        return Usage::reported();
    };
    let input = usage.get("input_tokens").and_then(Value::as_i64);
    let output = usage.get("output_tokens").and_then(Value::as_i64);
    let total = usage.get("total_tokens").and_then(Value::as_i64);
    let details = usage.get("input_tokens_details").and_then(Value::as_object);
    let cache_read = details
        .and_then(|details| details.get("cached_tokens"))
        .and_then(Value::as_i64);
    let cache_write = details
        .and_then(|details| details.get("cache_write_tokens"))
        .and_then(Value::as_i64);
    Usage {
        input,
        output,
        total,
        reasoning: None,
        cache_read,
        cache_write,
        input_includes_cache: true,
        output_includes_reasoning: false,
    }
}
