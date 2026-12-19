use super::{Operation, Projection, Registry, Surface, Tool, read_only};
use crate::{ContractError, PreparedCall};
use serde_json::{Map, Value};

impl Registry {
    /// Borrow the tools exposed on this surface, in tool-name order.
    /// The iterator and its items borrow only the registry, not the lookup key.
    pub fn iter_tools<'a>(
        &'a self,
        surface: &Surface,
    ) -> impl Iterator<Item = ToolRef<'a>> + use<'a> {
        self.tools
            .get_key_value(surface)
            .into_iter()
            .flat_map(move |(surface, tools)| {
                tools.iter().map(move |(name, tool)| ToolRef {
                    registry: self,
                    surface,
                    name,
                    tool,
                })
            })
    }

    /// Borrow a tool by its exposed name, or `None` if this surface does not expose it.
    pub fn tool(&self, surface: &Surface, name: &str) -> Option<ToolRef<'_>> {
        let (surface, tools) = self.tools.get_key_value(surface)?;
        let (name, tool) = tools.get_key_value(name)?;
        Some(ToolRef {
            registry: self,
            surface,
            name,
            tool,
        })
    }
}

/// A tool bound to one registry and surface. Copying it does not copy its schemas.
#[derive(Clone, Copy)]
pub struct ToolRef<'a> {
    registry: &'a Registry,
    surface: &'a Surface,
    name: &'a str,
    tool: &'a Tool,
}

impl<'a> ToolRef<'a> {
    pub fn surface(self) -> &'a Surface {
        self.surface
    }

    /// The public tool name, which can differ from the canonical operation name.
    pub fn name(self) -> &'a str {
        self.name
    }

    pub fn description(self) -> &'a str {
        &self.tool.description
    }

    /// The complete public argument schema, including `action` for grouped tools.
    pub fn input_schema(self) -> &'a Value {
        &self.tool.input_schema
    }

    /// Tool annotations, including the aggregate `readOnlyHint`.
    pub fn annotations(self) -> &'a Map<String, Value> {
        &self.tool.annotations
    }

    /// True only if every exposed operation is marked read-only. This is not authorization.
    pub fn read_only(self) -> bool {
        self.annotations()["readOnlyHint"] == true
    }

    /// One operation for a flat tool, or one per selector in action-name order.
    pub fn operations(self) -> impl Iterator<Item = OperationRef<'a>> {
        self.tool.indices().map(move |index| {
            let projection = &self.registry.projections[index];
            OperationRef {
                projection,
                operation: &self.registry.canonical[projection.operation].operation,
            }
        })
    }

    /// Prepare public arguments for this tool using the same checks as [`Registry::prepare`].
    /// Decode and authorize the result with the originating contract before dispatch.
    pub fn prepare(self, arguments: Value) -> Result<PreparedCall, ContractError> {
        self.registry.prepare_tool(self.tool, arguments)
    }
}

/// One projected operation of a [`ToolRef`].
#[derive(Clone, Copy)]
pub struct OperationRef<'a> {
    projection: &'a Projection,
    operation: &'a Operation,
}

impl<'a> OperationRef<'a> {
    /// Canonical name used by [`Registry::validate_output`].
    pub fn name(self) -> &'a str {
        &self.operation.name
    }

    /// The public selector for a grouped tool, or `None` for a flat tool.
    pub fn action(self) -> Option<&'a str> {
        self.projection.exposure.action.as_deref()
    }

    pub fn description(self) -> &'a str {
        &self.projection.description
    }

    /// Projected arguments without the grouped tool's selector.
    /// Use [`ToolRef::input_schema`] to advertise the complete call.
    pub fn input_schema(self) -> &'a Value {
        &self.projection.schema
    }

    /// Schema of this operation's successful result, not the response envelope.
    pub fn output_schema(self) -> &'a Value {
        &self.operation.output_schema
    }

    /// The operation's own annotations, before tool-level aggregation.
    pub fn annotations(self) -> Option<&'a Map<String, Value>> {
        self.projection.metadata.get("annotations")?.as_object()
    }

    /// The read-only hint for this projection alone.
    pub fn read_only(self) -> bool {
        read_only(&self.projection.metadata).unwrap_or(false)
    }
}
