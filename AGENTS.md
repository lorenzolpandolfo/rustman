# AGENTS.md

## Arquitetura (GPUI / Rust)

O projeto segue o padrão reativo do GPUI baseado em **Globals**, **Entities** e **Views**.

### Estrutura de Pastas
```text
src/
├── main.rs          # Inicialização do App, registro de Globals e janelas
├── services/        # I/O, HTTP, banco de dados, filesystem (Rust puro / Globals)
├── state/           # Regras de negócio e estado compartilhado (Entities sem Render)
├── views/           # Telas e estado estritamente visual (Entities com impl Render)
├── components/      # Componentes stateless reutilizáveis (impl RenderOnce)
└── models/          # DTOs, structs de domínio e tipos puros
```

## Regras por Camada

- **Services (`src/services/`)**:
  - Código Rust desacoplado da UI.
  - Registrados no `App` via `impl Global` e `cx.set_global(...)`.
  - Acessados exclusivamente pelas Entities de estado via `cx.global::<T>()`.
  - Nunca chamar services diretamente dentro de `render()`.

- **State / Regra de Negócio (`src/state/`)**:
  - Structs gerenciadas como `Entity<T>` sem `impl Render`.
  - Centralizam validações, transformações de dados e chamadas aos services.
  - Sempre chamar `cx.notify()` após mutações de estado que afetam a UI.
  - Usar `EventEmitter` para comunicação desacoplada entre Entities quando necessário.

- **Views (`src/views/`)**:
  - Implementam `Render`.
  - Mantêm apenas estado visual (foco, scroll, inputs temporários, modais).
  - Observam Entities de estado via `cx.observe(&entity, |_, _, cx| cx.notify()).detach()`.
  - Eventos de UI (`on_click`, `Actions`) apenas delegam para métodos da Entity de estado via `entity.update(cx, ...)`.

- **Components (`src/components/`)**:
  - Implementam `RenderOnce`.
  - Recebem dados e callbacks por parâmetro; não possuem estado próprio nem acessam `Global`.

## Chamadas HTTP e Tarefas Assíncronas

- Nunca bloquear a thread principal dentro de `render()` ou handlers de evento.
- Executar chamadas HTTP e I/O pesado dentro de `cx.spawn` (na Entity de estado) usando `cx.background_executor().spawn(...)` quando necessário.
- Ao concluir a tarefa assíncrona, atualizar o estado da Entity via `entity.update(cx, |this, cx| { ... cx.notify(); })`.
- Sempre gerenciar estados de `loading`, `data` e `error` na Entity de estado.

## Testes

- **Configuração**: Habilitar a feature `test-support` do `gpui` em `[dev-dependencies]`.
- **Unitários (`services/` e `models/`)**: Usar `#[test]` padrão do Rust, sem dependência do contexto do GPUI.
- **Integração de Estado (`state/` e `Globals`)**: Usar `#[gpui::test]` com `TestAppContext`, injetando fakes/mocks via `cx.set_global(...)` e usando `cx.run_until_parked()` para aguardar tarefas assíncronas.
- **Integração de UI (`views/`)**: Usar `#[gpui::test]` com `VisualTestContext` para montar janelas headless e simular interações e `Actions`.
- **Mocks de HTTP / I/O**: Preferir traits simples com implementações fake nos `Globals` ou `wiremock`/`mockito` para simular servidores HTTP.

## Convenções de Código

- Não adicionar comentários no código-fonte.
- Evitar abstrações, traits ou dependências desnecessárias.
- Manter funções pequenas e com responsabilidade única.
