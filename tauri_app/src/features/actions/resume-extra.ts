import type { ResumeActions, WorkspaceDataSource } from "../../api/data-source";
import type { TaskStore } from "../../shared/state/tasks";
import { selectedPersonaId } from "./persona";

const save=(text:string,name:string,type:string)=>{const url=URL.createObjectURL(new Blob([text],{type}));const a=document.createElement("a");a.href=url;a.download=name;a.click();setTimeout(()=>URL.revokeObjectURL(url),0)};
const report=(tasks:TaskStore,label:string,phase:"completed"|"failed",message:string)=>tasks.upsert({id:crypto.randomUUID(),label,phase,message,...(phase==="completed"?{progress:100}:{retryable:true})});

export function bind(root:HTMLElement,source:WorkspaceDataSource&ResumeActions,tasks:TaskStore){
 const persona=async()=>{const values=(await source.load()).personas;return values.find(x=>x.id===selectedPersonaId())??values[0]};
 root.querySelectorAll<HTMLButtonElement>("button").forEach(button=>{if(button.textContent?.includes("导出 Markdown")){button.disabled=false;button.addEventListener("click",async()=>{try{const p=await persona();if(!p)throw new Error("请先创建角色");const result=await source.generateResume(p.id,"clear")as Record<string,unknown>;save(String(result.markdown??result.content??""),"resume.md","text/markdown;charset=utf-8")}catch(error){report(tasks,"导出 Markdown","failed",(error as Error).message)}})}});
 const paper=root.querySelector(".paper");if(!paper)return;
 const chat=document.createElement("button");chat.className="secondary";chat.textContent="对话调优";
 chat.addEventListener("click",async()=>{const instruction=prompt("请输入调优要求");if(!instruction)return;try{const p=await persona();if(!p)throw new Error("请先创建角色");const proposal=await source.chatRefineResume(p.id,instruction)as Record<string,unknown>;if(proposal.requiresConfirmation!==true)throw new Error("后端未返回确认预览");const preview=String(proposal.refinedSummary??"");const baseVersionId=String(proposal.baseVersionId??"");if(!preview||!baseVersionId)throw new Error("后端预览响应不完整");if(!confirm(`预览：\n${preview}\n\n确认保存？`))return;const committed=await source.chatRefineResume(p.id,instruction,true,preview,baseVersionId)as Record<string,unknown>;if(!String(committed.id??committed.versionId??""))throw new Error("后端未返回新简历版本");report(tasks,"简历调优","completed","已生成并保存新的简历版本。")}catch(error){report(tasks,"简历调优","failed",(error as Error).message)}});
 paper.append(chat);
}
