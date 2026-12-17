import { TooltipProvider } from "@/components/ui/tooltip";
import { createRoot } from "react-dom/client";
import { lazy, Suspense } from "react";
import { Header } from "./components/Header";
import { Workflow } from "./sections/Workflow";
import { Hero } from "./sections/Hero";
const Showcase = lazy(() =>
  import("./sections/Showcase").then((m) => ({ default: m.Showcase })),
);
import { Guide, Footer } from "./sections/Guide";
import "./styles/site.css";

function App() {
  return (
    <>
      <a className="skip" href="#main">
        Skip to content
      </a>
      <div id="home" />
      <TooltipProvider delayDuration={400}>
        <Header />
        <main id="main">
          <Hero />
          <Suspense
            fallback={<div className="showcaseLoading" aria-busy="true" />}
          >
            <Showcase />
          </Suspense>
          <Workflow />
          <Guide />
        </main>
        <Footer />
      </TooltipProvider>
    </>
  );
}
createRoot(document.getElementById("root")!).render(<App />);
