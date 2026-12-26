use anyhow::Result;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tower_lsp::lsp_types::*;
use tower_lsp::{jsonrpc::Result as RpcResult, Client, LanguageServer, LspService, Server};

use crate::syntax_ocaml;

struct Backend {
    client: Client,
    docs: Arc<Mutex<HashMap<Url, String>>>,
}

#[tower_lsp::async_trait]
impl LanguageServer for Backend {
    async fn initialize(&self, _: InitializeParams) -> RpcResult<InitializeResult> {
        Ok(InitializeResult {
            capabilities: ServerCapabilities {
                document_symbol_provider: Some(OneOf::Left(true)),
                text_document_sync: Some(TextDocumentSyncCapability::Kind(
                    TextDocumentSyncKind::FULL,
                )),
                ..Default::default()
            },
            server_info: Some(ServerInfo {
                name: "mimi-lsp".to_string(),
                version: Some(env!("CARGO_PKG_VERSION").to_string()),
            }),
        })
    }

    async fn initialized(&self, _: InitializedParams) {
        self.client
            .log_message(MessageType::INFO, "mimi-lsp ready")
            .await;
    }

    async fn shutdown(&self) -> RpcResult<()> {
        Ok(())
    }

    async fn did_open(&self, params: DidOpenTextDocumentParams) {
        self.docs
            .lock()
            .unwrap()
            .insert(params.text_document.uri, params.text_document.text);
    }

    async fn did_change(&self, params: DidChangeTextDocumentParams) {
        if let Some(change) = params.content_changes.into_iter().last() {
            self.docs
                .lock()
                .unwrap()
                .insert(params.text_document.uri, change.text);
        }
    }

    async fn did_close(&self, params: DidCloseTextDocumentParams) {
        self.docs.lock().unwrap().remove(&params.text_document.uri);
    }

    async fn document_symbol(
        &self,
        params: DocumentSymbolParams,
    ) -> RpcResult<Option<DocumentSymbolResponse>> {
        let content = match self
            .docs
            .lock()
            .unwrap()
            .get(&params.text_document.uri)
            .cloned()
        {
            Some(c) => c,
            None => return Ok(None),
        };
        let parsed = match syntax_ocaml::parse(&content) {
            Ok(p) => p,
            Err(_) => return Ok(None),
        };

        let mut symbols = Vec::new();
        for rule in &parsed.rules {
            for target in &rule.targets {
                let kind = if parsed.phony.contains(target) {
                    SymbolKind::FUNCTION
                } else if rule.is_pattern {
                    SymbolKind::TYPE_PARAMETER
                } else {
                    SymbolKind::FILE
                };
                symbols.push(SymbolInformation {
                    name: target.clone(),
                    kind,
                    tags: None,
                    deprecated: None,
                    location: Location {
                        uri: params.text_document.uri.clone(),
                        range: Range::default(),
                    },
                    container_name: Some(if rule.is_pattern {
                        "pattern rule".into()
                    } else {
                        "rule".into()
                    }),
                });
            }
        }
        Ok(Some(DocumentSymbolResponse::Flat(symbols)))
    }
}

pub fn run() -> Result<()> {
    let rt = tokio::runtime::Runtime::new()?;
    rt.block_on(async {
        let stdin = tokio::io::stdin();
        let stdout = tokio::io::stdout();
        let (service, socket) = LspService::new(|client| Backend {
            client,
            docs: Arc::new(Mutex::new(HashMap::new())),
        });
        Server::new(stdin, stdout, socket).serve(service).await;
        Ok(())
    })
}
