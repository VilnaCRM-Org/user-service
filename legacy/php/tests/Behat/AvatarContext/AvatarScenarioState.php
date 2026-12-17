<?php

declare(strict_types=1);

namespace App\Tests\Behat\AvatarContext;

final class AvatarScenarioState
{
    private int $storedCountBefore = 0;
    private string $rememberedKey = '';
    private string $avatarPath = '';
    private string $graphQlBody = '';

    public function reset(): void
    {
        $this->storedCountBefore = 0;
        $this->rememberedKey = '';
        $this->avatarPath = '';
        $this->graphQlBody = '';
    }

    public function noteStoredCount(int $count): void
    {
        $this->storedCountBefore = $count;
    }

    public function storedCountBefore(): int
    {
        return $this->storedCountBefore;
    }

    public function remember(string $key): void
    {
        $this->rememberedKey = $key;
    }

    public function rememberedKey(): string
    {
        return $this->rememberedKey;
    }

    public function rememberAvatarPath(string $path): void
    {
        $this->avatarPath = $path;
        $this->rememberedKey = basename($path);
    }

    public function avatarPath(): string
    {
        return $this->avatarPath;
    }

    public function recordGraphQlBody(string $body): void
    {
        $this->graphQlBody = $body;
    }

    public function graphQlBody(): string
    {
        return $this->graphQlBody;
    }
}
