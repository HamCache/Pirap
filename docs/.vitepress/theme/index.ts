import type { Theme } from "vitepress";
import { useRoute } from "vitepress";
import DefaultTheme from "vitepress/theme";
import { h, onMounted, watch } from "vue";
import AlsoPlanned from "./components/AlsoPlanned.vue";
import CallToAction from "./components/CallToAction.vue";
import Faq from "./components/Faq.vue";
import FormatChips from "./components/FormatChips.vue";
import Planned from "./components/Planned.vue";
import ReleaseNote from "./components/ReleaseNote.vue";
import SectionHead from "./components/SectionHead.vue";
import Shot from "./components/Shot.vue";
import Split from "./components/Split.vue";
import Terms from "./components/Terms.vue";
import ThemeButton from "./components/ThemeButton.vue";
import "./style.css";

const markMain = () => {
  const content = document.getElementById("VPContent");
  if (content === null) return;
  if (document.querySelector("main")) content.removeAttribute("role");
  else content.setAttribute("role", "main");
};

export default {
  extends: DefaultTheme,
  Layout: () => h(DefaultTheme.Layout, null, { "doc-before": () => h(ReleaseNote), "nav-bar-content-after": () => h(ThemeButton) }),
  enhanceApp({ app }) {
    app.component("AlsoPlanned", AlsoPlanned);
    app.component("CallToAction", CallToAction);
    app.component("Faq", Faq);
    app.component("FormatChips", FormatChips);
    app.component("Planned", Planned);
    app.component("SectionHead", SectionHead);
    app.component("Shot", Shot);
    app.component("Split", Split);
    app.component("Terms", Terms);
  },
  setup() {
    const route = useRoute();
    onMounted(markMain);
    watch(() => route.path, markMain, { flush: "post" });
  },
} satisfies Theme;
