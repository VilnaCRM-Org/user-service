<?php

declare(strict_types=1);

namespace App\Tests\Behat\UserGraphQLContext;

use Behat\Behat\Context\Context;
use PHPUnit\Framework\Assert;

final class UserGraphQLTwoFactorEnabledContext implements Context
{
    public function __construct(private UserGraphQLState $state)
    {
    }

    /**
     * @Then the queried user's twoFactorEnabled should be :expected
     */
    public function queriedUserTwoFactorEnabledShouldBe(string $expected): void
    {
        $this->assertTwoFactorEnabledValue(
            $this->extractQueryNode($this->parseResponse()),
            filter_var($expected, FILTER_VALIDATE_BOOLEAN)
        );
    }

    /**
     * @Then the listed user's twoFactorEnabled should be :expected
     */
    public function listedUserTwoFactorEnabledShouldBe(string $expected): void
    {
        $collection = $this->extractQueryNode($this->parseResponse());
        Assert::assertNotEmpty($collection['edges']);

        $this->assertTwoFactorEnabledValue(
            $collection['edges'][0]['node'],
            filter_var($expected, FILTER_VALIDATE_BOOLEAN)
        );
    }

    /**
     * @Then the created user's twoFactorEnabled should be null without errors
     */
    public function createdUserTwoFactorEnabledShouldBeNull(): void
    {
        $data = $this->parseResponse();
        Assert::assertArrayNotHasKey('errors', $data);

        $mutationData = $this->extractQueryNode($data);
        Assert::assertArrayHasKey('user', $mutationData, 'Missing "user" in GraphQL data node.');
        Assert::assertIsArray($mutationData['user']);

        $this->assertTwoFactorEnabledValue($mutationData['user'], null);
    }

    /**
     * @return array<string, array|bool|int|string|null>
     */
    private function parseResponse(): array
    {
        Assert::assertNotNull(
            $this->state->getResponse(),
            'Response is null; did you call sendGraphQlRequest()?'
        );
        $data = json_decode(
            $this->state->getResponse()->getContent(),
            true,
            512,
            JSON_THROW_ON_ERROR
        );
        Assert::assertIsArray($data, 'GraphQL response is not a JSON object.');
        Assert::assertArrayHasKey('data', $data, 'GraphQL response has no "data" key.');
        Assert::assertIsArray($data['data'], 'GraphQL "data" is not an object.');

        return $data;
    }

    /**
     * @param array<string, array|bool|int|string|null> $data
     *
     * @return array<string, array|bool|int|string|null>
     */
    private function extractQueryNode(array $data): array
    {
        Assert::assertArrayHasKey(
            $this->state->getQueryName(),
            $data['data'],
            sprintf('Missing "%s" in GraphQL data.', $this->state->getQueryName())
        );
        $node = $data['data'][$this->state->getQueryName()];
        Assert::assertIsArray($node);

        return $node;
    }

    /**
     * @param array<string, array|bool|int|string|null> $user
     */
    private function assertTwoFactorEnabledValue(array $user, ?bool $expected): void
    {
        Assert::assertArrayHasKey('twoFactorEnabled', $user);
        Assert::assertSame($expected, $user['twoFactorEnabled']);
    }
}
