import {describe,expect,it} from "vitest";
import {FixtureDataSource} from "../../src/api/data-source";
import {renderError,renderLoading,renderPage} from "../../src/features/pages";
import {routes} from "../../src/shared/state/navigation";
describe("operable product pages",()=>{
 it("renders every frozen page and key journeys",async()=>{const data=await new FixtureDataSource().load();for(const route of routes){const html=renderPage(route.id,data);expect(html).toContain('id="page-title"');expect(html).toContain("button")}expect(renderPage("jobs",data)).toContain("假设分析");expect(renderPage("resumes",data)).toContain("比较版本");expect(renderPage("learning",data)).toContain("完成并转为经历")});
 it("renders loading and recoverable error states",()=>{expect(renderLoading()).toContain('aria-busy="true"');expect(renderError("断网")).toContain("重试")});
});
