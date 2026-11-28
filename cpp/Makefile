CXX ?= g++
CXXFLAGS ?= -O3 -std=c++17 -Wall -Wextra

shogi-ai-cpp: board.cpp evaluate.cpp search.cpp book.cpp main.cpp board.h evaluate.h search.h book.h
	$(CXX) $(CXXFLAGS) -o $@ board.cpp evaluate.cpp search.cpp book.cpp main.cpp

clean:
	rm -f shogi-ai-cpp
