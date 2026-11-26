use mergelint_model::{Likelihood, Question};
use mergelint_ports::{Oracle, OracleError};
use serde_json::{Value, json};
use std::fmt;
use std::time::Duration;

pub const SERVICE: &str = "https://api.typesafe.ai/v1/systemone";

#[derive(Clone)]
pub struct Jev {
    url: String,
    model: String,
    key: String,
    agent: ureq::Agent,
}

impl fmt::Debug for Jev {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Jev")
            .field("url", &self.url)
            .field("model", &self.model)
            .finish_non_exhaustive()
    }
}

impl Jev {
    pub fn new(url: &str, model: &str, key: &str, patience: Duration) -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(patience))
            .build()
            .new_agent();
        Self {
            url: url.to_owned(),
            model: model.to_owned(),
            key: key.to_owned(),
            agent,
        }
    }
}

impl Oracle for Jev {
    fn likelihood(&self, question: &Question) -> Result<Likelihood, OracleError> {
        let request = json!({
            "model": self.model,
            "state": question.state,
            "questions": {
                "answer": { "type": "noul", "instructions": question.ask }
            }
        });
        let mut response = self
            .agent
            .post(&self.url)
            .header("Authorization", format!("Bearer {}", self.key))
            .send_json(request)
            .map_err(|error| OracleError(format!("Jev did not answer: {error}")))?;
        let body = response
            .body_mut()
            .read_to_string()
            .map_err(|error| OracleError(format!("Jev's answer could not be read: {error}")))?;
        let reply: Value = serde_json::from_str(&body)
            .map_err(|error| OracleError(format!("Jev's answer is not JSON: {error}")))?;
        let probability = reply["answers"]["answer"]["noul"]
            .as_f64()
            .ok_or_else(|| OracleError("Jev's answer has no answers.answer.noul".to_owned()))?;
        Likelihood::from_probability(probability)
            .map_err(|invalid| OracleError(format!("Jev's answer is {invalid}")))
    }
}
