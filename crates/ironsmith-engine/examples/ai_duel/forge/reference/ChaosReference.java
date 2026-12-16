// SPDX-License-Identifier: GPL-3.0-or-later
import java.io.PrintWriter;
import java.nio.file.*;
import java.util.*;

// Extract only test inputs. The Rust controller never receives the
// parameters or reads the Java scripts. Each policy index corresponds
// to one set of actual RollPlanarDiceAi decisions in planar.txt.
public class ChaosReference {
    public static void main(String[] args) throws Exception {
        var rows=new TreeMap<String,String>();
        var policies=Arrays.asList(PlanarReference.policies);
        try(var files=Files.walk(Path.of(args[0],"cardsfolder"))){
            for(var file:files.filter(p->p.toString().endsWith(".txt")).toList()){
                var text=Files.readString(file);
                if(!text.contains("Types:Plane "))continue;
                String name="",hint="",oracle="";
                for(String line:text.lines().toList()){
                    if(line.startsWith("Name:"))name=line.substring(5);
                    if(line.startsWith("SVar:AIRollPlanarDieParams:"))hint=line.substring("SVar:AIRollPlanarDieParams:".length());
                    if(line.startsWith("Oracle:"))oracle=line.substring(7);
                }
                int policy=policies.indexOf(hint);
                if(policy<0)throw new AssertionError(hint);
                for(String line:oracle.split("\\\\n")){
                    if(!line.contains("chaos ensues"))continue;
                    // A second plane has an identical reanimation trigger.
                    // Retain the independent surveil trigger for context.
                    if(oracle.contains("surveil 2."))line="At the beginning of your upkeep, surveil 2.\\n"+line;
                    rows.put(name,policy+"\t"+name+"\t"+line);
                    break;
                }
            }
        }
        try(var out=new PrintWriter(args[1])){
            for(String row:rows.values())out.println(row);
        }
    }
}
