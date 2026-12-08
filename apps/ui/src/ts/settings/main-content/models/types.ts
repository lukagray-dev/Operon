/**
 * Provider metadata & descriptors for Models Settings (`models/types.ts`).
 */

import type { ModelCatalogEntry } from "../../../shared/types.js";

export interface ProviderMetadata {
  id: string;
  label: string;
  iconClass: string;
  defaultBaseUrl: string;
  requiresKey: boolean;
}

export const SUPPORTED_PROVIDERS: readonly ProviderMetadata[] = [
  {
    id: "gemini",
    label: "Google Gemini",
    iconClass: "icon-provider-google",
    defaultBaseUrl: "https://generativelanguage.googleapis.com",
    requiresKey: true,
  },
  {
    id: "anthropic",
    label: "Anthropic",
    iconClass: "icon-provider-anthropic",
    defaultBaseUrl: "https://api.anthropic.com",
    requiresKey: true,
  },
  {
    id: "openai",
    label: "OpenAI",
    iconClass: "icon-provider-openai",
    defaultBaseUrl: "https://api.openai.com/v1",
    requiresKey: true,
  },
  {
    id: "openrouter",
    label: "OpenRouter",
    iconClass: "icon-provider-openrouter",
    defaultBaseUrl: "https://openrouter.ai/api/v1",
    requiresKey: true,
  },
  {
    id: "groq",
    label: "Groq",
    iconClass: "icon-provider-groq",
    defaultBaseUrl: "https://api.groq.com/openai/v1",
    requiresKey: true,
  },
  {
    id: "deepseek",
    label: "DeepSeek",
    iconClass: "icon-provider-deepseek",
    defaultBaseUrl: "https://api.deepseek.com/v1",
    requiresKey: true,
  },
  {
    id: "mistral",
    label: "Mistral",
    iconClass: "icon-provider-mistral",
    defaultBaseUrl: "https://api.mistral.ai/v1",
    requiresKey: true,
  },
  {
    id: "moonshot",
    label: "Moonshot",
    iconClass: "icon-provider-moonshot",
    defaultBaseUrl: "https://api.moonshot.cn/v1",
    requiresKey: true,
  },
  {
    id: "qwen",
    label: "Qwen",
    iconClass: "icon-provider-qwen",
    defaultBaseUrl: "https://dashscope.aliyuncs.com/compatible-mode/v1",
    requiresKey: true,
  },
  {
    id: "nvidia",
    label: "NVIDIA NIM",
    iconClass: "icon-provider-nvidia",
    defaultBaseUrl: "https://integrate.api.nvidia.com/v1",
    requiresKey: true,
  },
  {
    id: "huggingface",
    label: "Hugging Face",
    iconClass: "icon-provider-huggingface",
    defaultBaseUrl: "https://api-inference.huggingface.co/v1",
    requiresKey: true,
  },
  {
    id: "ollama",
    label: "Ollama (Local)",
    iconClass: "icon-provider-ollama",
    defaultBaseUrl: "http://localhost:11434/v1",
    requiresKey: false,
  },
  {
    id: "custom",
    label: "Custom OpenAI-Compatible",
    iconClass: "icon-provider-custom",
    defaultBaseUrl: "",
    requiresKey: false,
  },
];

export interface ProviderDiscoverResult {
  provider_id: string;
  models: ModelCatalogEntry[];
}
