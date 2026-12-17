<?php

declare(strict_types=1);

namespace App\Tests\Behat\UserGraphQLContext;

use Behat\Behat\Context\Context;
use PHPUnit\Framework\Assert;

final class UserGraphQLErrorCodeContext implements Context
{
    public function __construct(private readonly UserGraphQLState $state)
    {
    }

    /**
     * @Then the graphql error code should be :code
     */
    public function theGraphQlErrorCodeShouldBe(string $code): void
    {
        Assert::assertSame($code, $this->extension('code'));
    }

    /**
     * @Then the graphql error status should be :status
     */
    public function theGraphQlErrorStatusShouldBe(string $status): void
    {
        Assert::assertSame((int) $status, $this->extension('status'));
    }

    /**
     * @Then the graphql error should have the path :operation
     */
    public function theGraphQlErrorShouldHaveThePath(string $operation): void
    {
        $error = $this->firstError();

        Assert::assertArrayHasKey('message', $error);
        Assert::assertSame([$operation], $error['path'] ?? null);
    }

    /**
     * @Then the graphql error retryAt should be an ISO 8601 timestamp
     */
    public function theGraphQlErrorRetryAtShouldBeAnIso8601Timestamp(): void
    {
        $retryAt = $this->extension('retryAt');

        Assert::assertIsString($retryAt);
        Assert::assertInstanceOf(
            \DateTimeImmutable::class,
            \DateTimeImmutable::createFromFormat(\DATE_ATOM, $retryAt)
        );
    }

    /**
     * @Then the graphql violation for path :path should have the code :code
     */
    public function theGraphQlViolationForPathShouldHaveTheCode(
        string $path,
        string $code
    ): void {
        $violations = $this->extension('violations');

        Assert::assertIsArray($violations);
        foreach ($violations as $violation) {
            if ($violation['path'] === $path) {
                Assert::assertArrayHasKey('message', $violation);
                Assert::assertSame($code, $violation['code'] ?? null);

                return;
            }
        }

        Assert::fail(sprintf('No violation for path "%s".', $path));
    }

    /**
     * @return array<string, array<string, array<int, array<string, string>>|int|string>|string>
     */
    private function firstError(): array
    {
        $response = $this->state->getResponse();
        Assert::assertNotNull($response, 'GraphQL response is missing.');
        $data = json_decode($response->getContent(), true, 512, JSON_THROW_ON_ERROR);

        Assert::assertIsArray($data);
        Assert::assertArrayHasKey('errors', $data);
        Assert::assertNotEmpty($data['errors']);

        return $data['errors'][0];
    }

    private function extension(string $key): array|bool|int|string|null
    {
        $error = $this->firstError();

        Assert::assertArrayHasKey('extensions', $error);
        Assert::assertArrayHasKey($key, $error['extensions']);

        return $error['extensions'][$key];
    }
}
