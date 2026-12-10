import type { Interactions } from "@google/genai";

import nativeJson from "../../testdata/fixtures/gemini_interactions_native_json.json";
import nativeStream from "../../testdata/fixtures/gemini_interactions_native_stream.json";
import statusMatrix from "../../testdata/fixtures/gemini_interactions_status_matrix.json";
import googleErrors from "../../testdata/fixtures/gemini_errors.json";
import chatToInteractions from "../../testdata/fixtures/openai_chat_to_interactions.json";
import responsesToInteractions from "../../testdata/fixtures/openai_responses_to_interactions.json";

/**
 * TypeScript widens string properties imported from JSON to `string`. Keep that
 * JSON-specific widening while checking every other field against the official
 * SDK declaration. Event/step discriminators are additionally pinned by the
 * fixture IDs, expected_step_order arrays, and the official event-name list.
 */
type OfficialJson<T> = T extends string
  ? string
  : T extends number
    ? number
    : T extends boolean
      ? boolean
      : T extends readonly unknown[]
        ? { [K in keyof T]: OfficialJson<T[K]> }
        : T extends object
          ? { [K in keyof T]: OfficialJson<T[K]> }
          : T;

type ContractMetadata = {
  sdk: string;
  version: string;
  source_repository: string;
  source_tag: string;
  source_commit: string;
};

type InteractionsRequest =
  Interactions.InteractionCreateParams.CreateModelInteractionParamsNonStreaming;

type ConversionFixtureCase = {
  id: string;
  scenario: string;
  source_request: Record<string, unknown>;
  expected_interactions_request: OfficialJson<InteractionsRequest>;
  upstream_interaction: OfficialJson<Interactions.Interaction>;
  expected_client_response: Record<string, unknown>;
  expected_diagnostics?: Array<{
    kind: string;
    field: string;
    value: unknown;
  }>;
  expected_step_order?: string[];
  expected_usage: {
    input: number;
    output: number;
    total: number;
    reasoning?: number;
    cache_read?: number;
    tool_use?: number;
  };
};

type GoogleRpcErrorFixture = {
  id: string;
  http_status: number;
  content_type: string;
  body: {
    error: {
      code: number;
      message: string;
      status: string;
      details?: Array<Record<string, unknown>>;
    };
  };
};

export const fixtureContracts = [
  nativeJson._contract,
  nativeStream._contract,
  statusMatrix._contract,
  googleErrors._contract,
  chatToInteractions._contract,
  responsesToInteractions._contract,
] satisfies readonly ContractMetadata[];

export const nativeInteraction = nativeJson.interaction satisfies OfficialJson<
  Interactions.Interaction & {
    future_server_field: {
      nested: Array<number | boolean | null | string>;
    };
  }
>;

// Pin each fixture event to a specific official declaration. JSON imports
// widen event_type to string, so the literal is overlaid before satisfies;
// every other field still comes from the fixture under test.
export const nativeEventShapes = {
  singleHopCreated: {
    ...nativeStream.single_hop.events.evt_001,
    event_type: "interaction.created",
  } satisfies OfficialJson<Interactions.InteractionCreatedEvent>,
  singleHopStatus: {
    ...nativeStream.single_hop.events.evt_002,
    event_type: "interaction.status_update",
  } satisfies OfficialJson<Interactions.InteractionStatusUpdate>,
  singleHopThoughtStart: {
    ...nativeStream.single_hop.events.evt_003,
    event_type: "step.start",
  } satisfies OfficialJson<Interactions.StepStart>,
  singleHopThoughtDelta: {
    ...nativeStream.single_hop.events.evt_004,
    event_type: "step.delta",
  } satisfies OfficialJson<Interactions.StepDelta>,
  singleHopThoughtStop: {
    ...nativeStream.single_hop.events.evt_005,
    event_type: "step.stop",
  } satisfies OfficialJson<Interactions.StepStop>,
  singleHopTextStart: {
    ...nativeStream.single_hop.events.evt_006,
    event_type: "step.start",
  } satisfies OfficialJson<Interactions.StepStart>,
  singleHopTextDelta: {
    ...nativeStream.single_hop.events.evt_007,
    event_type: "step.delta",
  } satisfies OfficialJson<Interactions.StepDelta>,
  singleHopTextStop: {
    ...nativeStream.single_hop.events.evt_008,
    event_type: "step.stop",
  } satisfies OfficialJson<Interactions.StepStop>,
  singleHopCompleted: {
    ...nativeStream.single_hop.events.evt_010,
    event_type: "interaction.completed",
  } satisfies OfficialJson<Interactions.InteractionCompletedEvent>,
  errorCreated: {
    ...nativeStream.error_stream.events.err_001,
    event_type: "interaction.created",
  } satisfies OfficialJson<Interactions.InteractionCreatedEvent>,
  errorStatus: {
    ...nativeStream.error_stream.events.err_002,
    event_type: "interaction.status_update",
  } satisfies OfficialJson<Interactions.InteractionStatusUpdate>,
  errorEvent: {
    ...nativeStream.error_stream.events.err_003,
    event_type: "error",
  } satisfies OfficialJson<Interactions.ErrorEvent>,
  continuationCreated: {
    ...nativeStream.requires_continuation.events.cont_001,
    event_type: "interaction.created",
  } satisfies OfficialJson<Interactions.InteractionCreatedEvent>,
  continuationStatus: {
    ...nativeStream.requires_continuation.events.cont_002,
    event_type: "interaction.status_update",
  } satisfies OfficialJson<Interactions.InteractionStatusUpdate>,
  continuationStart: {
    ...nativeStream.requires_continuation.events.cont_003,
    event_type: "step.start",
  } satisfies OfficialJson<Interactions.StepStart>,
  continuationDelta: {
    ...nativeStream.requires_continuation.events.cont_004,
    event_type: "step.delta",
  } satisfies OfficialJson<Interactions.StepDelta>,
  continuationStop: {
    ...nativeStream.requires_continuation.events.cont_005,
    event_type: "step.stop",
  } satisfies OfficialJson<Interactions.StepStop>,
  continuationCompleted: {
    ...nativeStream.requires_continuation.events.cont_006,
    event_type: "interaction.completed",
  } satisfies OfficialJson<Interactions.InteractionCompletedEvent>,
  toolCreated: {
    ...nativeStream.tool_stream.events.tool_001,
    event_type: "interaction.created",
  } satisfies OfficialJson<Interactions.InteractionCreatedEvent>,
  toolStart: {
    ...nativeStream.tool_stream.events.tool_002,
    event_type: "step.start",
  } satisfies OfficialJson<Interactions.StepStart>,
  toolArgumentsDelta: {
    ...nativeStream.tool_stream.events.tool_003,
    event_type: "step.delta",
  } satisfies OfficialJson<Interactions.StepDelta>,
  toolStop: {
    ...nativeStream.tool_stream.events.tool_004,
    event_type: "step.stop",
  } satisfies OfficialJson<Interactions.StepStop>,
  toolCompleted: {
    ...nativeStream.tool_stream.events.tool_005,
    event_type: "interaction.completed",
  } satisfies OfficialJson<Interactions.InteractionCompletedEvent>,
};

export const unknownOpaqueEvent = {
  ...nativeStream.single_hop.unknown_opaque_event,
  event_type: "future.opaque",
} satisfies {
  event_type: "future.opaque";
  sequence: number;
  payload: {
    keep: Array<string | { nested: boolean }>;
  };
};

type UnknownOpaqueIsOutsideSdk =
  typeof unknownOpaqueEvent extends Interactions.InteractionSSEEvent
    ? false
    : true;
export const unknownOpaqueIsOutsideSdk: UnknownOpaqueIsOutsideSdk = true;

export const officialEventNames = [
  "interaction.created",
  "interaction.status_update",
  "step.start",
  "step.delta",
  "step.stop",
  "interaction.completed",
  "error",
] as const satisfies readonly Interactions.InteractionSSEEvent["event_type"][];

export const statusCases = statusMatrix.cases satisfies readonly {
  status: string;
  classification: string;
  terminal: boolean;
  success: boolean;
  diagnostic?: string;
  interaction: OfficialJson<Interactions.Interaction>;
}[];

export const googleHttpErrors =
  googleErrors.http_errors satisfies readonly GoogleRpcErrorFixture[];
export const googleStreamError =
  googleErrors.stream_error.event satisfies OfficialJson<Interactions.ErrorEvent>;

export const chatConversionCases =
  chatToInteractions.cases satisfies readonly ConversionFixtureCase[];
export const responsesConversionCases =
  responsesToInteractions.cases satisfies readonly ConversionFixtureCase[];

export const eofFragmentFixture =
  "testdata/fixtures/gemini_interactions_stream_eof_fragment.bin";
